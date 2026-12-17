//! Assignment-target type conversions for `Simulator::convert_for_target`:
//! the frame-slot branch (a procedure formal keeps its declared kind) and
//! the flat-signal branch (integer↔real conversions at the target's kind).
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::Simulator;
use hdl_ir::value::Value;
use hdl_ir::{Expr, SigKind};

/// Decode two's-complement bits of width `w` as a signed f64 (see
/// `operand_f64` — zero-extension turned `r <= -2` into 4294967294.0).
fn f64_from_signed_bits(n: u64, w: usize) -> f64 {
    if w < 64 {
        if (n >> (w - 1)) & 1 == 1 {
            ((n | (u64::MAX << w)) as i64) as f64
        } else {
            n as f64
        }
    } else if w == 64 {
        // A 64-bit integer converts as signed, not as its unsigned bit
        // pattern (2**64 + value).
        (n as i64) as f64
    } else {
        n as f64
    }
}

/// A frame slot (below `locals.len()`) is not a flat signal: its declared
/// kind travels on the value's real marker (see `proc_frame`). Converting
/// against `flat.signals[i]` would consult an unrelated signal that shares
/// the small slot id — an integer-kind one rounds a real copy to its
/// integer bits. Returns `None` when `i` is not a frame slot.
pub(super) fn frame_slot_value(locs: &[Value], i: usize, v: Value) -> Option<Value> {
    if i >= locs.len() {
        return None;
    }
    if locs[i].real && !v.real {
        // The slot is a scalar real; an integer-marked operand carries
        // signed bits at its own width.
        let f = v
            .to_u64()
            .map_or(0.0, |n| f64_from_signed_bits(n, v.width()));
        return Some(Value::from_f64(f));
    }
    Some(v)
}

/// Convert a value assigned to the flat signal at id `i`. A real-marked
/// value (mem word of a real array, function slot holding f64 bits) stays
/// real even though the expr carries no type metadata; leaf RHS shapes
/// answer without a subtree walk.
pub(super) fn flat_target_value(
    sim: &Simulator,
    i: usize,
    rhs: &Expr,
    v: Value,
    locals: Option<&Vec<Value>>,
) -> Value {
    if i >= sim.flat.signals.len() {
        return v;
    }
    let sig = &sim.flat.signals[i];
    let target_real = sig.kind == SigKind::Real;
    // A scalar real target is exactly 64 bits. An array-of-real signal
    // (width > 64, same SigKind::Real so indexed element reads decode f64)
    // carries a bit blob, not one number: a whole-array copy must pass
    // through unscaled, or the int→real arm truncates it to the low word's
    // integer value re-wrapped as an f64 (`arr := F()` losing all but the
    // last element).
    let scalar_real = sig.width.max(1) == 64;
    let src_real = match rhs {
        Expr::Real(_) => true,
        Expr::Lit(_) => false,
        Expr::Sig(s) => sim.sig_flags(*s, locals).0,
        _ => sim.expr_real(rhs, locals),
    } || v.real;
    if target_real && scalar_real && !src_real {
        // Integer -> real signal assignment; a real signal never holds a
        // metavalue: unknown integer bits convert to the numeric 0.0.
        let f = v
            .to_u64()
            .map_or(0.0, |n| f64_from_signed_bits(n, v.width()));
        return Value::from_f64(f);
    }
    if !target_real && src_real && v.width() == 64 && sig.real_ranges.is_empty() {
        return int_target_from_real(sig.width.max(1), &v);
    }
    v
}

/// A 64-bit real assigned to an integer-kind target rounds to the target's
/// width. Only a 64-bit value is a scalar real: a real-marked wider blob
/// (record/array of reals via `Value::concat`) is a bit field copy, not one
/// number — converting it would `to_f64`-fail to all-X. A target with
/// registered real-field ranges (a record whose fields are real) is
/// bit-width-identical to a 64-bit real but receives the raw blob too
/// (`rec_sig <= mk(77.0)` storing 77.0, not its integer round) — the int
/// coercion here exists for scalar integer targets only.
fn int_target_from_real(w: usize, v: &Value) -> Value {
    match v.to_f64() {
        Some(f) => Value::from_u64(w, (f.round() as i64) as u64),
        None => Value::x(w),
    }
}
