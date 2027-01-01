//! `$random`/`$urandom` support: xorshift64* RNG mirroring the kernel.
//!
//! The interpreter's RNG (hdl-sim `sim/rng.rs` + `rand.rs`) is one
//! xorshift64* stream: `next_u64` advances `x ^= x>>12; x ^= x<<25; x ^= x>>27`,
//! and `next_u32` returns `(next_u64().wrapping_mul(0x2545F4914F6CDD1D)) >> 32`.
//! The default seed is `0x243F6A8885A308D3`. The AOT embeds the same
//! algorithm in the generated Sim so `$random`/`$urandom` draws match the
//! interpreter bit-for-bit for a given seed.
//!
//! Scope: all codegen contexts. The RNG state is a `Cell<u64>` so the
//! helpers take `&self` — function bodies are `&self` methods and can draw
//! from the same stream as process-level code.

use super::codegen::Codegen;

/// Default RNG seed, matching hdl-sim `rand::DEFAULT_SEED`.
pub(super) const DEFAULT_RNG_SEED: u64 = 0x243F6A8885A308D3;

/// Resolve the CLI seed, preserving the kernel's zero-means-default rule.
pub(super) fn initial_seed(seed: Option<u64>) -> u64 {
    match seed {
        Some(0) | None => DEFAULT_RNG_SEED,
        Some(seed) => seed,
    }
}

impl Codegen<'_> {
    pub(super) fn emit_rng_helper(&mut self) {
        if !self.uses_rng.get() {
            return;
        }
        self.out.push_str("impl Sim {\n");
        self.out.push_str(
            r#"    fn next_u64(&self) -> u64 {
        let mut x = self.rng_state.get();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state.set(x);
        x
    }

    fn next_random(&self) -> u32 {
        (self.next_u64().wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }

    fn rng_below(&self, n: u64) -> u64 {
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

    fn urandom_range(&self, lo: i64, hi: i64) -> Option<i64> {
        if hi < lo {
            return None;
        }
        let span = hi as i128 - lo as i128 + 1;
        let off = if span >= 1i128 << 64 {
            self.next_u64() as i128
        } else {
            self.rng_below(span as u64) as i128
        };
        Some((lo as i128 + off) as i64)
    }
"#,
        );
        self.out.push_str("}\n\n");
    }
}
