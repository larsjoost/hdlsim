use super::{known_binary_literal, known_two_sided, known_volatile_expr, volatile_width};
use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::Expr;
use std::collections::BTreeSet;

pub(super) fn known_actual(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    arg: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    visiting.remove(&index);
    let known = known_volatile_expr(flat, caller, arg, visiting);
    visiting.insert(index);
    known
}

fn known_indexed_actual_width(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    args: &[Expr],
    slot: usize,
) -> bool {
    volatile_width(flat, caller, &args[slot - 1]) == flat.functions[index].slots[slot]
}

fn known_exact_actual_width(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    args: &[Expr],
) -> bool {
    known_indexed_actual_width(flat, caller, index, args, 1)
}

fn known_binary_actual_width(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    args: &[Expr],
    op: BinOp,
) -> bool {
    !matches!(op, BinOp::Div | BinOp::Mod | BinOp::Shl | BinOp::Shr)
        || known_exact_actual_width(flat, caller, index, args)
}

pub(super) fn known_arg_binary_return(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    args: &[Expr],
    rhs: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    let Expr::Bin { op, l, r } = rhs else {
        return false;
    };
    match (l.as_ref(), r.as_ref()) {
        (Expr::Sig(1), Expr::Lit(value)) | (Expr::Lit(value), Expr::Sig(1))
            if known_binary_literal(*op, value, matches!(r.as_ref(), Expr::Lit(_)))
                && known_binary_actual_width(flat, caller, index, args, *op) =>
        {
            known_actual(flat, caller, index, &args[0], visiting)
        }
        (Expr::Sig(1), Expr::Call { .. })
            if known_two_sided(*op) && known_exact_actual_width(flat, caller, index, args) =>
        {
            known_actual(flat, caller, index, &args[0], visiting)
                && known_volatile_expr(flat, Some(index), r, visiting)
        }
        (Expr::Call { .. }, Expr::Sig(1))
            if known_two_sided(*op) && known_exact_actual_width(flat, caller, index, args) =>
        {
            known_volatile_expr(flat, Some(index), l, visiting)
                && known_actual(flat, caller, index, &args[0], visiting)
        }
        _ => false,
    }
}

fn known_indexed_actual(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    args: &[Expr],
    slot: usize,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    visiting.remove(&index);
    let known = known_volatile_expr(flat, caller, &args[slot - 1], visiting);
    visiting.insert(index);
    known
}

pub(super) fn known_two_arg_binary_return(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    args: &[Expr],
    rhs: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    let Expr::Bin { op, l, r } = rhs else {
        return false;
    };
    let (left, right) = match (l.as_ref(), r.as_ref()) {
        (Expr::Sig(1), Expr::Sig(2)) => (1, 2),
        (Expr::Sig(2), Expr::Sig(1)) => (2, 1),
        _ => return false,
    };
    if !known_two_sided(*op)
        || !known_indexed_actual_width(flat, caller, index, args, left)
        || !known_indexed_actual_width(flat, caller, index, args, right)
    {
        return false;
    }
    known_indexed_actual(flat, caller, index, args, left, visiting)
        && known_indexed_actual(flat, caller, index, args, right, visiting)
}
