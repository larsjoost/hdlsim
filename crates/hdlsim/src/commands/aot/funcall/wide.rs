//! Width proofs for runtime functions with arguments wider than 64 bits.

use super::func_expr_width;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, SigKind};

pub(super) fn slots_ok(f: &FlatFunc) -> bool {
    f.ret_width <= 64
        && f.slots
            .iter()
            .skip(1)
            .take(f.arity)
            .all(|&w| w > 0 && w <= 128)
        && f.slots.iter().skip(f.arity + 1).all(|&w| w > 0 && w <= 64)
}

pub(super) fn has_args(f: &FlatFunc) -> bool {
    f.slots
        .iter()
        .skip(1)
        .take(f.arity)
        .any(|&width| width > 64)
}

pub(super) fn expr_ok(flat: Option<(&Flat, usize)>, expr: &Expr, f: &FlatFunc) -> bool {
    if !has_args(f) {
        return true;
    }
    let width = func_expr_width(expr, &f.slots, flat);
    if width == 0 || width > 128 {
        return false;
    }
    if matches!(expr, Expr::Lit(value) if !value.is_known()) {
        return false;
    }
    if let Expr::Bin {
        op: BinOp::Shl | BinOp::Shr | BinOp::Sar,
        r,
        ..
    } = expr
    {
        if func_expr_width(r, &f.slots, flat) > 64 {
            return false;
        }
    }
    !matches!(
        expr,
        Expr::Sel { .. }
            | Expr::Concat(_)
            | Expr::Un { .. }
            | Expr::Bin {
                op: BinOp::Mul
                    | BinOp::Pow
                    | BinOp::Rol
                    | BinOp::Ror
                    | BinOp::Lt
                    | BinOp::Le
                    | BinOp::Gt
                    | BinOp::Ge
                    | BinOp::Eq
                    | BinOp::Ne
                    | BinOp::EqStrict
                    | BinOp::NeStrict
                    | BinOp::EqM
                    | BinOp::NeM
                    | BinOp::LtM
                    | BinOp::LeM
                    | BinOp::GtM
                    | BinOp::GeM
                    | BinOp::LogAnd
                    | BinOp::LogOr,
                ..
            }
    )
}

pub(super) fn call_arg_ok(flat: &Flat, expr: &Expr) -> bool {
    match expr {
        Expr::Sig(sid) => {
            flat.signals
                .get(*sid as usize)
                .is_some_and(|signal| signal.kind != SigKind::Real)
                && super::super::wide::expr_sig_width(flat, *sid) <= 128
                && !super::super::wide::is_wide(flat, *sid)
        }
        Expr::Lit(value) => value.is_known() && !value.real && value.width() <= 128,
        Expr::Signed(e) | Expr::Resize { e, .. } => call_arg_ok(flat, e),
        _ => false,
    }
}

pub(in super::super) fn max_slot_width(flat: &Flat) -> usize {
    flat.functions
        .iter()
        .enumerate()
        .filter(|(index, _)| super::supported_function(flat, *index))
        .flat_map(|(_, function)| function.slots.iter().copied())
        .max()
        .unwrap_or(1)
}
