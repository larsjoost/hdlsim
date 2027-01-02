use super::funcall::{is_comparison, is_unit_result};
use super::{known_binary_literal, known_two_sided, known_volatile_expr, volatile_width};
use hdl_ir::elab::Flat;
use hdl_ir::value::{BinOp, UnOp};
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
    if (matches!(op, BinOp::Pow | BinOp::Sar) || is_comparison(op))
        && flat.functions[index].slots[1] > 64
    {
        return false;
    }
    !(matches!(
        op,
        BinOp::Div | BinOp::Mod | BinOp::Pow | BinOp::Shl | BinOp::Shr | BinOp::Sar
    ) || is_comparison(op))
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
    let direct = match (l.as_ref(), r.as_ref()) {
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
    };
    direct || known_arg_tree(flat, caller, index, args, rhs, visiting)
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
    let direct = match (l.as_ref(), r.as_ref()) {
        (Expr::Sig(1), Expr::Sig(2)) => Some((1, 2)),
        (Expr::Sig(2), Expr::Sig(1)) => Some((2, 1)),
        _ => None,
    };
    if let Some((left, right)) = direct {
        if known_two_sided(*op)
            && known_indexed_actual_width(flat, caller, index, args, left)
            && known_indexed_actual_width(flat, caller, index, args, right)
            && known_indexed_actual(flat, caller, index, args, left, visiting)
            && known_indexed_actual(flat, caller, index, args, right, visiting)
        {
            return true;
        }
    }
    known_arg_tree(flat, caller, index, args, rhs, visiting)
}

pub(super) fn known_arg_tree(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    args: &[Expr],
    rhs: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    let arity = args.len();
    if arity == 0 {
        return false;
    }
    let mut used = BTreeSet::new();
    let mut volatile_leaves = 0;
    if !known_tree(
        flat,
        index,
        arity,
        rhs,
        &mut used,
        &mut volatile_leaves,
        visiting,
    ) {
        return false;
    }
    for slot in 1..=arity {
        if !used.contains(&slot)
            || !known_indexed_actual_width(flat, caller, index, args, slot)
            || !known_indexed_actual(flat, caller, index, args, slot, visiting)
        {
            return false;
        }
    }
    true
}

fn known_tree(
    flat: &Flat,
    index: usize,
    arity: usize,
    e: &Expr,
    used: &mut BTreeSet<usize>,
    volatile_leaves: &mut usize,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    match e {
        Expr::Lit(value) => value.is_known() && !value.real,
        Expr::Sig(slot) if *slot > 0 && *slot as usize <= arity => {
            used.insert(*slot as usize);
            *volatile_leaves += 1;
            true
        }
        Expr::Call { args, .. } if args.is_empty() => {
            if known_volatile_expr(flat, Some(index), e, visiting) {
                *volatile_leaves += 1;
                true
            } else {
                false
            }
        }
        Expr::Un {
            op: UnOp::BNot | UnOp::Neg | UnOp::Pos,
            e,
        } => {
            let before = *volatile_leaves;
            known_tree(flat, index, arity, e, used, volatile_leaves, visiting)
                && *volatile_leaves > before
        }
        Expr::Un { op, e } if is_unit_result(*op) => {
            let before = *volatile_leaves;
            volatile_width(flat, Some(index), e) <= 64
                && known_tree(flat, index, arity, e, used, volatile_leaves, visiting)
                && *volatile_leaves > before
        }
        Expr::Bin { op, l, r }
            if matches!(
                *op,
                BinOp::Div | BinOp::Mod | BinOp::Pow | BinOp::Shl | BinOp::Shr | BinOp::Sar
            ) =>
        {
            let before = *volatile_leaves;
            known_tree_width(flat, index, *op, l, r)
                && known_literal_right(*op, r)
                && known_tree(flat, index, arity, l, used, volatile_leaves, visiting)
                && *volatile_leaves > before
        }
        Expr::Bin { op, l, r } if known_two_sided(*op) => {
            known_tree_width(flat, index, *op, l, r)
                && known_tree(flat, index, arity, l, used, volatile_leaves, visiting)
                && known_tree(flat, index, arity, r, used, volatile_leaves, visiting)
        }
        _ => false,
    }
}

fn known_tree_width(flat: &Flat, index: usize, op: BinOp, l: &Expr, r: &Expr) -> bool {
    let left = volatile_width(flat, Some(index), l);
    left == volatile_width(flat, Some(index), r)
        && ((!matches!(op, BinOp::Pow | BinOp::Sar) && !is_comparison(op)) || left <= 64)
}

fn known_literal_right(op: BinOp, e: &Expr) -> bool {
    let Expr::Lit(value) = e else {
        return false;
    };
    known_binary_literal(op, value, true)
}
