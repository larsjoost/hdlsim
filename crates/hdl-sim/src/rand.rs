//!
//! Seeded RNG and a small deterministic constraint solver — the engine behind
//! reproducible stimulus (`--seed N` / do-file `seed N`) and the `$urandom`,
//! `$urandom_range`, and `$rand_solve` system functions.
//!
//! Pipeline position: support module of `hdl-sim`; the kernel (`sim`) owns the
//! RNG state (persisted in checkpoints), this module provides the algorithms.
//!
//! Invariants:
//! - xorshift64* only: std-only, deterministic for a fixed seed.
//! - `Rng::next_u32` is bit-identical to the kernel's `$random` value, so both
//!   draw from one shared stream per seed.
//! - `below`/`range` use rejection sampling: uniform, no modulo bias.
//! - Parsing and solving never panic on spec text; failures are `Err(String)`.
//! - The solver explores at most `max_attempts` candidate assignments and is
//!   deterministic for a fixed seed and budget.

use std::collections::HashMap;

mod constraint;
mod parser;

pub use constraint::{CBinOp, CExpr, CUnOp, Domain, Spec};
pub use parser::parse_spec;

/// Seed used when `--seed 0` / no seed is given (matches `Simulator`'s default).
pub const DEFAULT_SEED: u64 = 0x243F6A8885A308D3;

/// Default candidate budget for [`solve_spec`] (`$rand_solve`).
pub const DEFAULT_SOLVE_ATTEMPTS: u32 = 10_000;

/// Range domains up to this size are enumerated (shuffled); larger ranges are
/// sampled at up to `SAMPLE_MAX` random candidates per variable.
const ENUM_DOMAIN_MAX: u64 = 256;
const SAMPLE_MAX: usize = 64;

/// xorshift64* generator.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// New generator from a seed (`0` selects [`DEFAULT_SEED`]).
    pub fn new(seed: u64) -> Rng {
        Rng::from_state(seed)
    }

    /// Wrap a raw xorshift64* state (`0` selects [`DEFAULT_SEED`]).
    pub fn from_state(state: u64) -> Rng {
        Rng {
            state: if state == 0 { DEFAULT_SEED } else { state },
        }
    }

    /// Current raw state (for checkpointing).
    pub fn state(&self) -> u64 {
        self.state
    }

    /// Next raw xorshift64* value, advancing the state.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x
    }

    /// Next 32-bit value — bit-identical to the kernel's `$random` output.
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64().wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }

    /// Uniform value in `0..n` (`n <= 1` yields 0); rejection sampling.
    pub fn below(&mut self, n: u64) -> u64 {
        if n <= 1 {
            return 0;
        }
        let threshold = n.wrapping_neg() % n;
        loop {
            let r = self.next_u64();
            if r >= threshold {
                return r % n;
            }
        }
    }

    /// Uniform value in the inclusive range `lo..=hi`; `None` if `hi < lo`.
    pub fn range(&mut self, lo: i64, hi: i64) -> Option<i64> {
        if hi < lo {
            return None;
        }
        let span = hi as i128 - lo as i128 + 1; // in 1..=2^64
        let off = if span >= 1i128 << 64 {
            self.next_u64() as i128
        } else {
            self.below(span as u64) as i128
        };
        Some((lo as i128 + off) as i64)
    }

    /// True with probability `num/den` (`den == 0` is always false).
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        if den == 0 {
            return false;
        }
        if num >= den {
            return true;
        }
        self.below(den) < num
    }

    /// In-place Fisher-Yates shuffle.
    pub fn shuffle<T>(&mut self, xs: &mut [T]) {
        for i in (1..xs.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            xs.swap(i, j);
        }
    }

    /// Uniform random element of `xs`.
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> Option<&'a T> {
        if xs.is_empty() {
            None
        } else {
            let i = self.below(xs.len() as u64) as usize;
            Some(&xs[i])
        }
    }
}

/// Solve `spec` with `rng`: returns the variable bindings in declaration
/// order, or `None` when no solution is found within `max_attempts`
/// candidate assignments. Deterministic for a fixed seed and budget.
pub fn solve(rng: &mut Rng, spec: &Spec, max_attempts: u32) -> Option<Vec<(String, i64)>> {
    let mut s = Solver {
        rng,
        spec,
        attempts: 0,
        max_attempts,
    };
    let mut env: Vec<(String, i64)> = Vec::with_capacity(spec.domains.len());
    if s.assign(0, &mut env) {
        Some(env)
    } else {
        None
    }
}

/// Parse `text` and solve it: `Ok(bindings)` in declaration order, or `Err`
/// with a human-readable reason (parse error / budget exhausted).
pub fn solve_spec(
    rng: &mut Rng,
    text: &str,
    max_attempts: u32,
) -> Result<Vec<(String, i64)>, String> {
    let spec = parse_spec(text)?;
    match solve(rng, &spec, max_attempts) {
        Some(b) => Ok(b),
        None => Err(format!(
            "no solution found within {} attempts",
            max_attempts
        )),
    }
}

struct Solver<'a> {
    rng: &'a mut Rng,
    spec: &'a Spec,
    attempts: u32,
    max_attempts: u32,
}

impl<'a> Solver<'a> {
    fn assign(&mut self, idx: usize, env: &mut Vec<(String, i64)>) -> bool {
        if idx == self.spec.domains.len() {
            return true;
        }
        let (name, domain) = &self.spec.domains[idx];
        for v in self.candidates(domain) {
            if self.attempts >= self.max_attempts {
                return false;
            }
            self.attempts += 1;
            env.push((name.clone(), v));
            if self.consistent(env) && self.assign(idx + 1, env) {
                return true;
            }
            env.pop();
        }
        false
    }

    /// Forward check: every constraint whose variables are all bound must
    /// evaluate to nonzero (division by zero with all vars bound fails too).
    fn consistent(&self, env: &[(String, i64)]) -> bool {
        let map: HashMap<String, i64> = env.iter().map(|(n, v)| (n.clone(), *v)).collect();
        self.spec.constraints.iter().all(|c| {
            let mut vars = Vec::new();
            c.vars(&mut vars);
            if vars.iter().all(|v| map.contains_key(v)) {
                matches!(c.eval(&map), Some(x) if x != 0)
            } else {
                true
            }
        })
    }

    /// Candidate values for a domain: shuffled enumeration for small domains,
    /// random samples for large ones.
    fn candidates(&mut self, domain: &Domain) -> Vec<i64> {
        match domain {
            Domain::Set(vs) => {
                let mut v = vs.clone();
                self.rng.shuffle(&mut v);
                v
            }
            Domain::Range(lo, hi) => {
                let span = (*hi as i128 - *lo as i128 + 1).max(0);
                if span == 0 {
                    return Vec::new();
                }
                if span <= ENUM_DOMAIN_MAX as i128 {
                    let mut v: Vec<i64> = (*lo..=*hi).collect();
                    self.rng.shuffle(&mut v);
                    v
                } else {
                    // Large span: random samples first (unconstrained fields
                    // get uniform values), then boundary values so tight
                    // constraints near lo/hi (e.g. `x > 10; x < 20` on an
                    // int) are still reached by backtracking.
                    let mut v = Vec::new();
                    while v.len() < SAMPLE_MAX {
                        let x = self.rng.range(*lo, *hi).unwrap_or(*lo);
                        if !v.contains(&x) {
                            v.push(x);
                        }
                    }
                    let edge = 128.min(span as usize);
                    for x in *lo..(*lo + edge as i64) {
                        if !v.contains(&x) {
                            v.push(x);
                        }
                    }
                    for x in (*hi - edge as i64 + 1)..=*hi {
                        if !v.contains(&x) {
                            v.push(x);
                        }
                    }
                    v
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(bindings: &[(String, i64)]) -> HashMap<String, i64> {
        bindings.iter().cloned().collect()
    }

    #[test]
    fn rng_is_deterministic_per_seed() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
        let mut c = Rng::new(7);
        assert_ne!(a.next_u32(), c.next_u32());
    }

    #[test]
    fn next_u32_matches_kernel_random() {
        // The kernel's `$random` is (xorshift64*(x) * 0x2545F4914F6CDD1D) >> 32.
        let mut r = Rng::from_state(DEFAULT_SEED);
        let mut x = DEFAULT_SEED;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        let expect = (x.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32;
        assert_eq!(r.next_u32(), expect);
        assert_eq!(r.state(), x);
    }

    #[test]
    fn below_is_bounded_and_roughly_uniform() {
        let mut r = Rng::new(1);
        let mut counts = [0u32; 10];
        for _ in 0..10_000 {
            let v = r.below(10);
            assert!(v < 10);
            counts[v as usize] += 1;
        }
        for c in counts {
            assert!(c > 500, "bucket count {} too small", c);
        }
    }

    #[test]
    fn range_is_inclusive_and_bounded() {
        let mut r = Rng::new(9);
        for _ in 0..1_000 {
            let v = r.range(5, 9).unwrap();
            assert!((5..=9).contains(&v));
        }
        assert!(r.range(9, 5).is_none());
        assert!(r.range(i64::MIN, i64::MAX).is_some());
    }

    #[test]
    fn chance_edges() {
        let mut r = Rng::new(3);
        assert!(!r.chance(0, 10));
        assert!(r.chance(10, 10));
        assert!(!r.chance(1, 0));
    }

    #[test]
    fn shuffle_is_a_deterministic_permutation() {
        let mut r = Rng::new(5);
        let mut v: Vec<i64> = (0..20).collect();
        r.shuffle(&mut v);
        let mut sorted = v.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..20).collect::<Vec<_>>());
        let mut r2 = Rng::new(5);
        let mut v2: Vec<i64> = (0..20).collect();
        r2.shuffle(&mut v2);
        assert_eq!(v, v2);
    }

    #[test]
    fn parses_domains_and_constraints() {
        let s = parse_spec("a: 0..10; b: 1, 2, 4; a + b == 10 && a != b;").unwrap();
        assert_eq!(s.domains.len(), 2);
        assert_eq!(s.domains[0], ("a".to_string(), Domain::Range(0, 10)));
        assert_eq!(s.domains[1], ("b".to_string(), Domain::Set(vec![1, 2, 4])));
        assert_eq!(s.constraints.len(), 1);
        assert!(parse_spec("a: 1..2; a ==").is_err());
        assert!(parse_spec("a: 1..2; 1 ==").is_err());
        assert!(parse_spec("a: 1..1; a: 2..2").is_err());
        assert!(parse_spec("a: x..2").is_err());
    }

    #[test]
    fn expr_eval_precedence_and_errors() {
        let env = HashMap::from([("a".to_string(), 3i64), ("b".to_string(), 4i64)]);
        let e = parse_spec("a + b * 2 == 11").unwrap().constraints[0].clone();
        assert_eq!(e.eval(&env), Some(1));
        let e2 = parse_spec("!(a == 3) || b / 0 != 0").unwrap().constraints[0].clone();
        assert_eq!(e2.eval(&env), None); // division by zero -> undecidable
        let e3 = parse_spec("(a - b) < 0").unwrap().constraints[0].clone();
        assert_eq!(e3.eval(&env), Some(1));
        let unbound = HashMap::new();
        assert_eq!(e3.eval(&unbound), None);
    }

    #[test]
    fn solve_satisfies_constraints_deterministically() {
        let spec = parse_spec("a: 0..10; b: 0..10; a + b == 10; a != b").unwrap();
        let s1 = solve(&mut Rng::new(42), &spec, DEFAULT_SOLVE_ATTEMPTS).unwrap();
        let s2 = solve(&mut Rng::new(42), &spec, DEFAULT_SOLVE_ATTEMPTS).unwrap();
        assert_eq!(s1, s2);
        let env = env_of(&s1);
        for c in &spec.constraints {
            assert_eq!(c.eval(&env), Some(1));
        }
    }

    #[test]
    fn solve_set_domain_and_unsat() {
        let spec = parse_spec("op: 1, 2, 4, 8; op != 2").unwrap();
        let s = solve(&mut Rng::new(1), &spec, DEFAULT_SOLVE_ATTEMPTS).unwrap();
        assert!(matches!(s[0].1, 1 | 4 | 8));
        let bad = parse_spec("a: 1..1; a == 2").unwrap();
        assert!(solve(&mut Rng::new(1), &bad, DEFAULT_SOLVE_ATTEMPTS).is_none());
    }

    #[test]
    fn solve_respects_budget() {
        let spec = parse_spec("a: 0..1000; b: 0..1000; a + b == 1999").unwrap();
        assert!(solve(&mut Rng::new(1), &spec, 2).is_none());
    }

    #[test]
    fn solve_spec_reports_errors() {
        assert!(solve_spec(&mut Rng::new(1), "a: 1..1; a == 2", 100).is_err());
        assert!(solve_spec(&mut Rng::new(1), "a: x..2", 100).is_err());
        let ok = solve_spec(&mut Rng::new(1), "a: 0..5", 100).unwrap();
        assert_eq!(ok.len(), 1);
        assert!((0..=5).contains(&ok[0].1));
    }
}
