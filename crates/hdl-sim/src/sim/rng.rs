//! The kernel `$random` RNG: one xorshift64* stream behind a `Cell`, run
//! through `with_rng` so every draw persists its advanced state and stays
//! reproducible across checkpoint/restore (`--seed` overrides the seed).
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use crate::rand::{self, Rng};

use super::build;
use super::Simulator;

impl Simulator {
    /// Run `f` with the kernel RNG, persisting the advanced state. The state
    /// lives in `self.rng`, which checkpoints serialize, so stimulus drawn
    /// here stays reproducible across checkpoint/restore.
    pub(super) fn with_rng<T>(&self, f: impl FnOnce(&mut Rng) -> T) -> T {
        let mut r = Rng::from_state(self.rng.get());
        let out = f(&mut r);
        self.rng.set(r.state());
        out
    }

    /// `$random`/`$urandom` value (xorshift64*), advancing the seed.
    pub fn next_random(&self) -> u32 {
        self.with_rng(|r| r.next_u32())
    }

    /// `$urandom` — same stream and values as `$random`, seeded via `--seed`.
    pub fn urandom(&self) -> u32 {
        self.next_random()
    }

    /// `$urandom_range(lo, hi)` — uniform in the inclusive range (`None` when
    /// `hi < lo`); rejection-sampled, so no modulo bias.
    pub fn urandom_range(&self, lo: i64, hi: i64) -> Option<i64> {
        self.with_rng(|r| r.range(lo, hi))
    }

    /// Solve a `$rand_solve` constraint spec with the kernel RNG; returns the
    /// variable bindings in declaration order. Advances the RNG, so a fixed
    /// `--seed` reproduces the same solution.
    pub fn rand_solve(&self, spec: &str, max_attempts: u32) -> Result<Vec<(String, i64)>, String> {
        self.with_rng(|r| rand::solve_spec(r, spec, max_attempts))
    }

    /// Current `$random` RNG state.
    pub fn seed(&self) -> u64 {
        self.rng.get()
    }

    /// Override the `$random` RNG seed (0 keeps the built-in default), e.g.
    /// from `--seed` for reproducible stimulus. Persisted in checkpoints.
    pub fn set_seed(&self, seed: u64) {
        self.rng.set(if seed == 0 {
            build::DEFAULT_RNG_SEED
        } else {
            seed
        });
    }
}
