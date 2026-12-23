//! Real-typed expression classification and f64 code generation.
//!
//! Real signals store their IEEE-754 f64 bit pattern in the same `u64`
//! slot as integer signals (`SigKind::Real`). At codegen time we
//! classify each expression as real-typed or integer-typed (mirroring
//! the interpreter's `expr_real`) and emit `f64::from_bits` / `.to_bits()`
//! conversions at the boundaries. Real arithmetic uses native f64
//! operations with GHDL-compatible flush-to-zero (FTZ) for subnormal
//! results.

use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, SigKind, UnOp};

/// Whether a signal is real-typed.
pub(super) fn sig_is_real(flat: &Flat, sid: hdl_ir::SigId) -> bool {
    flat.signals
        .get(sid as usize)
        .is_some_and(|s| s.kind == SigKind::Real)
}

/// Whether an expression is real-typed. Mirrors the interpreter's
/// `expr_real` (sim/type_flags.rs) but simplified for codegen: no
/// function-frame locals, no memoization.
pub(super) fn expr_is_real(flat: &Flat, e: &Expr) -> bool {
    match e {
        Expr::Real(_) => true,
        Expr::Sig(sid) => sig_is_real(flat, *sid),
        Expr::Signed(e) | Expr::Stream { e, .. } => expr_is_real(flat, e),
        Expr::Sel { e, msb, lsb } => sel_is_real(flat, e, msb, lsb),
        Expr::Idx { e, .. } => {
            if let Expr::Sig(sid) = &**e {
                sig_is_real(flat, *sid)
            } else {
                false
            }
        }
        Expr::Bin { op, l, r } => {
            let lr = expr_is_real(flat, l);
            let rr = expr_is_real(flat, r);
            matches!(
                op,
                BinOp::Add
                    | BinOp::Sub
                    | BinOp::Mul
                    | BinOp::Div
                    | BinOp::Mod
                    | BinOp::Rem
                    | BinOp::Pow
            ) && (lr || rr)
        }
        Expr::Un { op, e } => {
            matches!(op, UnOp::Neg | UnOp::Pos | UnOp::Abs) && expr_is_real(flat, e)
        }
        Expr::Resize { e, .. } => expr_is_real(flat, e),
        Expr::Cond { c, t, e } => {
            expr_is_real(flat, c) || expr_is_real(flat, t) || expr_is_real(flat, e)
        }
        _ => false,
    }
}

/// Whether a constant part-select reads a real-typed record field.
/// Mirrors the interpreter's `sel_real_len`: checks the signal's
/// `real_ranges` for the selected bit range.
fn sel_is_real(flat: &Flat, e: &Expr, msb: &Expr, lsb: &Expr) -> bool {
    let (Some(m), Some(l)) = (const_bound(msb), const_bound(lsb)) else {
        return false;
    };
    let Some((root, m, l)) = const_sel_chain(flat, e, m, l) else {
        return false;
    };
    let Expr::Sig(sid) = root else {
        return false;
    };
    flat.signals
        .get(*sid as usize)
        .is_some_and(|s| s.real_ranges.iter().any(|&(lo, hi)| lo == l && hi == m))
}

/// Constant bound of a select expression (literal or constant arithmetic).
fn const_bound(e: &Expr) -> Option<u32> {
    if let Expr::Lit(v) = e {
        return v.to_u64().map(|x| x as u32);
    }
    if let Expr::Bin { op, l, r } = e {
        let (a, b) = (const_bound(l)?, const_bound(r)?);
        return match op {
            BinOp::Add => a.checked_add(b),
            BinOp::Sub => a.checked_sub(b),
            BinOp::Mul => a.checked_mul(b),
            BinOp::Div => a.checked_div(b),
            _ => None,
        };
    }
    None
}

/// Root signal and absolute bit range of a constant select chain.
/// Mirrors the interpreter's `const_sel_chain`.
fn const_sel_chain<'a>(
    flat: &Flat,
    base: &'a Expr,
    m: u32,
    l: u32,
) -> Option<(&'a Expr, u32, u32)> {
    match base {
        Expr::Sig(_) => Some((base, m, l)),
        Expr::Sel {
            e: inner,
            msb: m1,
            lsb: l1,
        } => {
            let (root, _, bl) =
                const_sel_chain(flat, inner, const_bound(m1)?, const_bound(l1)?)?;
            Some((root, bl + m, bl + l))
        }
        Expr::Call { name, args, .. }
            if name == hdl_ir::internal_names::FUNC_CONST_IDX && args.len() == 3 =>
        {
            let Expr::Sig(_) = &args[0] else {
                return None;
            };
            let idx = const_bound(&args[1])?;
            let w = const_bound(&args[2])?.max(1);
            Some((&args[0], idx * w + m, idx * w + l))
        }
        Expr::Idx { e, i } => {
            let Expr::Sig(sid) = &**e else {
                return None;
            };
            if flat
                .signals
                .get(*sid as usize)
                .is_some_and(|sig| sig.mem.is_some())
            {
                return Some((&**e, m, l));
            }
            let idx = const_bound(i)?;
            let row_w = flat
                .signals
                .get(*sid as usize)
                .map(|sig| sig.width.max(1) as u32)
                .unwrap_or(1);
            Some((&**e, idx * row_w + m, idx * row_w + l))
        }
        _ => None,
    }
}

/// Whether a binary operator is a real arithmetic op (propagates realness).
pub(super) fn is_real_arith(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Div
            | BinOp::Mod
            | BinOp::Rem
            | BinOp::Pow
    )
}

/// Whether a binary operator is a real comparison op (yields 1-bit result).
pub(super) fn is_real_compare(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::EqStrict
            | BinOp::NeStrict
    )
}

/// Whether a unary operator is valid on a real operand.
pub(super) fn is_real_unop(op: UnOp) -> bool {
    matches!(op, UnOp::Neg | UnOp::Pos | UnOp::Abs)
}
