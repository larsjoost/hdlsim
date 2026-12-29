//! `$random`/`$urandom` support: xorshift64* RNG mirroring the kernel.
//!
//! The interpreter's RNG (hdl-sim `sim/rng.rs` + `rand.rs`) is one
//! xorshift64* stream: `next_u64` advances `x ^= x>>12; x ^= x<<25; x ^= x>>27`,
//! and `next_u32` returns `(next_u64().wrapping_mul(0x2545F4914F6CDD1D)) >> 32`.
//! The default seed is `0x243F6A8885A308D3`. The AOT embeds the same
//! algorithm in the generated Sim so `$random`/`$urandom` draws match the
//! interpreter bit-for-bit for a given seed.
//!
//! Scope: process-level and continuous-assign codegen only (`&mut self`
//! contexts). Function bodies are `&self` methods and cannot mutate the RNG
//! state; the funcall `expr_ok` rejects `random`/`urandom` calls there.

use super::codegen::Codegen;

/// Default RNG seed, matching hdl-sim `rand::DEFAULT_SEED`.
pub(super) const DEFAULT_RNG_SEED: u64 = 0x243F6A8885A308D3;

impl Codegen<'_> {
    pub(super) fn emit_rng_helper(&mut self) {
        if !self.uses_rng.get() {
            return;
        }
        self.out.push_str("impl Sim {\n");
        self.out.push_str(
            r#"    fn next_random(&mut self) -> u32 {
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        (x.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }
"#,
        );
        self.out.push_str("}\n\n");
    }
}
