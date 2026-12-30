//! Constant shift/rotate folding for the exact folder, mirroring the
//! kernel's shift semantics quirks included: the result keeps the left
//! width (`bin_result_width`), a signed side takes the signed path where
//! the amount extends to the left width per its own signedness
//! (`eval_bin_signed` — `sign_extend` never narrows, `resize` truncates),
//! Shl/Shr fill zero for amounts of 64 or more (`arith_basic`), Sar masks
//! the amount mod 64 after truncating it to u32 and sign-fills from the
//! top bit (`arith_sar`), and rotates reduce the amount mod the width
//! (`arith_rotate`).

use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::Expr;

use super::const_abs::Operand;

/// True for the shift/rotate operators, whose result keeps the left width.
pub(super) fn is_shift(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
    )
}

/// Exact constant shift/rotate over evaluated operands. Widths over 64 bits
/// stay rejected so those forms keep their explicit interpreter fallback.
pub(super) fn eval_shift(op: BinOp, left: Operand, right: Operand) -> Option<Operand> {
    let w = left.width.max(1);
    if w > 64 {
        return None;
    }
    let m = mask(w);
    let a = left.masked_value() as u64;
    let b = shift_amount(&left, &right, w, m)?;
    let value = shift_value(op, a, b, w, m)?;
    Some(Operand {
        value,
        width: w,
        signed: left.signed,
    })
}

/// The amount reading: the plain operand reading on the unsigned path; on
/// the signed path the amount extends to the left width per its own
/// signedness — sign_extend never narrows (a wider amount keeps its full
/// reading), resize truncates to the left width.
fn shift_amount(left: &Operand, right: &Operand, w: usize, m: u128) -> Option<u64> {
    if !left.signed && !right.signed {
        return Some(right.masked_value() as u64);
    }
    if right.signed {
        if w >= right.width {
            return Some(right.extended_value(w)? as u64);
        }
        return Some(right.masked_value() as u64);
    }
    Some((right.masked_value() & m) as u64)
}

/// The shifted value for one operator, mirroring the kernel's
/// `arith_basic`/`arith_sar`/`arith_rotate` on the u64 readings.
fn shift_value(op: BinOp, a: u64, b: u64, w: usize, m: u128) -> Option<u128> {
    let value = match op {
        BinOp::Shl => {
            if b >= 64 {
                0
            } else {
                ((a as u128) << b) & m
            }
        }
        BinOp::Shr => {
            if b >= 64 {
                0
            } else {
                u128::from(a >> b) & m
            }
        }
        BinOp::Sar => {
            let sh = (b as u32) % 64;
            let sa = if w >= 64 {
                ((a as i64) >> sh) as u64
            } else if (a >> (w - 1)) & 1 == 1 {
                (((a | (u64::MAX << w)) as i64) >> sh) as u64
            } else {
                a >> sh
            };
            u128::from(sa) & m
        }
        BinOp::Rol | BinOp::Ror => rotate_value(op, a, b, w, m),
        _ => return None,
    };
    Some(value)
}

/// Rotates mirror `arith_rotate`: the amount reduces mod 64 for 64-bit
/// values and mod the width otherwise, after truncating to u32.
fn rotate_value(op: BinOp, a: u64, b: u64, w: usize, m: u128) -> u128 {
    let am = a & (m as u64);
    if w >= 64 {
        let sh = (b as u32) % 64;
        return u128::from(if op == BinOp::Rol {
            am.rotate_left(sh)
        } else {
            am.rotate_right(sh)
        });
    }
    let sh = (b as u32) % (w as u32);
    if sh == 0 {
        return u128::from(am);
    }
    let rotated = if op == BinOp::Rol {
        (am << sh) | (am >> (w as u32 - sh))
    } else {
        (am >> sh) | (am << (w as u32 - sh))
    };
    u128::from(rotated & (m as u64))
}

fn mask(width: usize) -> u128 {
    (1u128 << width) - 1
}

/// The runtime shift path reads the amount operand raw, while the kernel's
/// signed path extends it to the left width per its own signedness
/// (`eval_bin_signed`): a signed amount narrower than the left sign-extends
/// (changing the reading when the amount is negative) and an unsigned
/// amount wider than the left truncates. Where the kernel stays defined
/// those shapes would emit a wrong value, so they keep the explicit
/// interpreter fallback; constant amounts that read the same either way
/// (non-negative sign extension, truncation no-op) stay on AOT, and shapes
/// where the kernel itself yields X (left width over 64 with sign
/// extension) are left to the 2-state contract.
pub(super) fn check_amount(flat: &Flat, op: BinOp, l: &Expr, r: &Expr) -> Result<(), String> {
    if !is_shift(op) {
        return Ok(());
    }
    if crate::commands::run_options().aot_4state {
        return Ok(());
    }
    let ls = super::check::expr_signed(flat, l);
    let rs = super::check::expr_signed(flat, r);
    if !ls && !rs {
        return Ok(());
    }
    let w = super::expr::expr_width(flat, l).max(1);
    let rw = super::expr::expr_width(flat, r).max(1);
    let folded = super::const_abs::eval(r);
    if rs && w > rw && w <= 64 {
        let non_negative = folded
            .as_ref()
            .is_some_and(|o| o.masked_value() & (1u128 << (o.width - 1)) == 0);
        if !non_negative {
            return Err("signed shift amount extension".into());
        }
    }
    if !rs && rw > w {
        let fits = folded
            .as_ref()
            .is_some_and(|o| w >= 128 || o.masked_value() < (1u128 << w));
        if !fits {
            return Err("signed shift amount extension".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
