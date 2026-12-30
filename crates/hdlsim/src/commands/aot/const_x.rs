//! Compile-time 4-state constant evaluation: returns (value, x_mask) for
//! constant expressions, tracking X bits through bitwise operations with
//! the kernel's X-extension semantics for mixed-width operands.
//!
//! Used by the replicate-count check to distinguish "constant expression
//! whose value has X bits" (interpreter's to_u64() returns None, count
//! becomes 0 via unwrap_or) from "constant expression with a known value".

use hdl_ir::value::BinOp;
use hdl_ir::{Expr, Value};

/// Literal X mask: 1-bits where the literal's bits are not known 0/1.
fn lit_x_mask(v: &Value) -> u128 {
    let mut mask = 0u128;
    for (b, bit) in v.bits().iter().enumerate().take(128) {
        if !hdl_ir::value::is_known(*bit) {
            mask |= 1u128 << b;
        }
    }
    mask
}

/// Literal value as u128 (X/Z bits read as 0).
fn lit_value(v: &Value) -> u128 {
    let mut val = 0u128;
    for (b, bit) in v.bits().iter().enumerate().take(128) {
        if *bit == hdl_ir::value::V1 {
            val |= 1u128 << b;
        }
    }
    val
}

/// X-extension mask: bits at or above `narrow` up to `wide` set to 1.
fn x_extend(narrow: usize, wide: usize) -> u128 {
    if narrow >= wide || wide > 128 {
        return 0;
    }
    ((1u128 << wide) - 1) ^ ((1u128 << narrow) - 1)
}

/// Evaluate a constant expression with 4-state semantics. Returns
/// `Some((value, x_mask))` for expressions over literals and bitwise
/// operators; `None` for anything else (non-constant, unsupported op).
pub(super) fn const_eval_x(e: &Expr) -> Option<(u128, u128)> {
    match e {
        Expr::Lit(v) => {
            if v.real {
                None
            } else {
                Some((lit_value(v), lit_x_mask(v)))
            }
        }
        Expr::Signed(inner) => const_eval_x(inner),
        Expr::Un { op, e } => {
            let (va, xa) = const_eval_x(e)?;
            match op {
                hdl_ir::value::UnOp::BNot => {
                    let w = expr_width_x(e)?;
                    let mask = if w >= 128 {
                        u128::MAX
                    } else {
                        (1u128 << w) - 1
                    };
                    Some(((!va) & mask & !xa, xa & mask))
                }
                _ => None,
            }
        }
        Expr::Bin { op, l, r } => bin_eval_x(*op, l, r),
        _ => None,
    }
}

/// Evaluate a bitwise binary operation with 4-state semantics, X-extending
/// the narrower operand to the wider width.
fn bin_eval_x(op: BinOp, l: &Expr, r: &Expr) -> Option<(u128, u128)> {
    let (va, xa) = const_eval_x(l)?;
    let (vb, xb) = const_eval_x(r)?;
    let wl = expr_width_x(l)?;
    let wr = expr_width_x(r)?;
    let w = wl.max(wr);
    let mask = if w >= 128 {
        u128::MAX
    } else {
        (1u128 << w) - 1
    };
    let xa = xa | x_extend(wl, w);
    let xb = xb | x_extend(wr, w);
    match op {
        BinOp::BAnd => {
            let x = ((xa | xb) & (va | xa) & (vb | xb)) & mask;
            let val = (va & vb & !x) & mask;
            Some((val, x))
        }
        BinOp::BOr => {
            let x = ((xa | xb) & !(va & !xa) & !(vb & !xb)) & mask;
            let val = ((va | vb) & !x) & mask;
            Some((val, x))
        }
        BinOp::BXor => {
            let x = (xa | xb) & mask;
            let val = ((va ^ vb) & !x) & mask;
            Some((val, x))
        }
        _ => None,
    }
}

/// Static width of a constant expression (literals and wrappers only).
fn expr_width_x(e: &Expr) -> Option<usize> {
    match e {
        Expr::Lit(v) => Some(v.width()),
        Expr::Signed(inner) => expr_width_x(inner),
        Expr::Un { e, .. } => expr_width_x(e),
        Expr::Bin { l, r, .. } => Some(expr_width_x(l)?.max(expr_width_x(r)?)),
        _ => None,
    }
}
