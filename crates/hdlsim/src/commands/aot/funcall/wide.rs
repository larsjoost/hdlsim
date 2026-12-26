//! Width proofs for runtime function slots and call-site expressions.

use super::func_expr_width;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, ShapeBind, SigKind};

pub(super) fn slots_ok(f: &FlatFunc) -> bool {
    f.ret_width <= 128
        && f.slots
            .iter()
            .skip(1)
            .take(f.arity)
            .all(|&w| w > 0 && w <= 128)
        && f.slots.iter().skip(f.arity + 1).all(|&w| w > 0 && w <= 128)
}

pub(super) fn has_wide_slots(f: &FlatFunc) -> bool {
    f.slots.iter().any(|&width| width > 64)
}

pub(super) fn expr_ok(flat: Option<(&Flat, usize)>, expr: &Expr, f: &FlatFunc) -> bool {
    let strict = f.ret_width > 64 || contains_wide_call(flat, expr);
    if !has_wide_slots(f) && !strict {
        return true;
    }
    all_expr(expr, &mut |node| func_node_ok(flat, node, f, strict))
}

fn func_node_ok(flat: Option<(&Flat, usize)>, expr: &Expr, f: &FlatFunc, strict: bool) -> bool {
    let width = func_expr_width(expr, &f.slots, flat);
    if width == 0 || width > 128 {
        return false;
    }
    if strict && super::real::expr_is_real(flat, f, expr) {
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
    if strict {
        strict_shape_ok(expr)
    } else {
        legacy_shape_ok(expr)
    }
}

fn legacy_shape_ok(expr: &Expr) -> bool {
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

fn strict_shape_ok(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(_) | Expr::Sig(_) => true,
        Expr::Call { shapes, .. } => shapes.is_empty(),
        Expr::Signed(e) | Expr::Resize { e, .. } => direct_expr(e),
        Expr::Bin { op, .. } => strict_bin_op(*op),
        _ => false,
    }
}

fn direct_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(_) | Expr::Sig(_) => true,
        Expr::Signed(e) | Expr::Resize { e, .. } => direct_expr(e),
        _ => false,
    }
}

fn strict_bin_op(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Shl
            | BinOp::Shr
            | BinOp::Sar
            | BinOp::BAnd
            | BinOp::BOr
            | BinOp::BXor
            | BinOp::BNand
            | BinOp::BNor
            | BinOp::BXnor
    )
}

pub(super) fn func_call_arg_ok(
    flat: Option<(&Flat, usize)>,
    expr: &Expr,
    caller: &FlatFunc,
) -> bool {
    all_expr(expr, &mut |node| func_node_ok(flat, node, caller, true))
}

pub(super) fn call_arg_ok(flat: &Flat, expr: &Expr) -> bool {
    all_expr(expr, &mut |node| site_node_ok(flat, node))
}

fn site_node_ok(flat: &Flat, expr: &Expr) -> bool {
    let width = super::super::expr::expr_width(flat, expr);
    if width == 0 || width > 128 || super::super::real::expr_is_real(flat, expr) {
        return false;
    }
    if !strict_shape_ok(expr) {
        return false;
    }
    match expr {
        Expr::Lit(value) => value.is_known() && !value.real,
        Expr::Sig(sid) => {
            flat.signals
                .get(*sid as usize)
                .is_some_and(|signal| signal.kind != SigKind::Real)
                && super::super::wide::expr_sig_width(flat, *sid) <= 128
                && !super::super::wide::is_wide(flat, *sid)
        }
        Expr::Call { name, args, .. } => {
            super::lookup::find_function(flat, name, args.len()).is_some()
        }
        Expr::Bin {
            op: BinOp::Shl | BinOp::Shr | BinOp::Sar,
            r,
            ..
        } => super::super::expr::expr_width(flat, r) <= 64,
        _ => true,
    }
}

pub(in super::super) fn check_context(flat: &Flat, expr: &Expr) -> Result<(), String> {
    if !contains_wide_return(flat, expr) {
        return Ok(());
    }
    if call_arg_ok(flat, expr) {
        Ok(())
    } else {
        Err("unsupported expr: wide function expression".into())
    }
}

pub(in super::super) fn check_narrow_expr(flat: &Flat, expr: &Expr) -> Result<(), String> {
    if contains_wide_return(flat, expr) {
        return Err("unsupported expr: wide function result in narrow context".into());
    }
    super::super::check::check_expr(flat, expr)
}

fn contains_wide_call(flat: Option<(&Flat, usize)>, expr: &Expr) -> bool {
    any_expr(expr, &mut |node| {
        let Expr::Call { name, args, .. } = node else {
            return false;
        };
        call_needs_strict_proof(flat, name, args.len())
    })
}

fn call_needs_strict_proof(flat: Option<(&Flat, usize)>, name: &str, arity: usize) -> bool {
    let Some((flat, caller)) = flat else {
        return true;
    };
    super::lookup::find_callee(flat, name, arity, caller).is_some_and(|idx| {
        let f = &flat.functions[idx];
        f.ret_width > 64
            || f.slots
                .iter()
                .skip(1)
                .take(f.arity)
                .any(|&width| width > 64)
    })
}

fn contains_wide_return(flat: &Flat, expr: &Expr) -> bool {
    any_expr(expr, &mut |node| {
        let Expr::Call { name, args, .. } = node else {
            return false;
        };
        super::lookup::find_function(flat, name, args.len())
            .is_some_and(|idx| flat.functions[idx].ret_width > 64)
    })
}

fn all_expr(expr: &Expr, pred: &mut dyn FnMut(&Expr) -> bool) -> bool {
    !any_expr(expr, &mut |node| !pred(node))
}

fn any_expr(expr: &Expr, pred: &mut dyn FnMut(&Expr) -> bool) -> bool {
    if pred(expr) {
        return true;
    }
    match expr {
        Expr::Un { e, .. }
        | Expr::Stream { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. }
        | Expr::Signed(e) => any_expr(e, pred),
        Expr::Bin { l, r, .. } => any_expr(l, &mut *pred) || any_expr(r, pred),
        Expr::Cond { c, t, e } => {
            any_expr(c, &mut *pred) || any_expr(t, &mut *pred) || any_expr(e, pred)
        }
        Expr::Call { args, shapes, .. } => any_exprs(args, &mut *pred) || any_shapes(shapes, pred),
        Expr::Concat(parts) => any_exprs(parts, pred),
        Expr::Replicate { count, e } => any_expr(count, &mut *pred) || any_expr(e, pred),
        Expr::Sel { e, msb, lsb } => {
            any_expr(e, &mut *pred) || any_expr(msb, &mut *pred) || any_expr(lsb, pred)
        }
        Expr::Idx { e, i } => any_expr(e, &mut *pred) || any_expr(i, pred),
        Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => false,
    }
}

fn any_exprs(exprs: &[Expr], pred: &mut dyn FnMut(&Expr) -> bool) -> bool {
    for expr in exprs {
        if any_expr(expr, &mut *pred) {
            return true;
        }
    }
    false
}

fn any_shapes(shapes: &[ShapeBind], pred: &mut dyn FnMut(&Expr) -> bool) -> bool {
    for shape in shapes {
        if any_expr(&shape.lo, &mut *pred) || any_expr(&shape.asc, &mut *pred) {
            return true;
        }
        for (lo, size) in &shape.dims {
            if any_expr(lo, &mut *pred) || any_expr(size, &mut *pred) {
                return true;
            }
        }
    }
    false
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
