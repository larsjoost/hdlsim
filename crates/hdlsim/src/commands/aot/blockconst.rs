//! Process-local constant propagation and exact known-literal folding.

use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, SigId, Stmt, Value};
use std::collections::HashMap;

pub(super) type Constants = HashMap<SigId, Expr>;

pub(super) fn normalize_flat(flat: &mut Flat) -> bool {
    let source = flat.clone();
    let mut changed = false;
    for proc in &mut flat.procs {
        let mut constants = Constants::new();
        changed |= fold_stmt(&source, &mut proc.body, &mut constants);
    }
    changed
}

fn fold_stmt(flat: &Flat, stmt: &mut Stmt, constants: &mut Constants) -> bool {
    match stmt {
        Stmt::Spanned { inner, .. } => fold_stmt(flat, inner, constants),
        Stmt::Block(stmts) => {
            let mut changed = false;
            for stmt in stmts {
                changed |= fold_stmt(flat, stmt, constants);
            }
            changed
        }
        Stmt::Assign { lhs, rhs, nba } => {
            let changed = fold_expr(flat, rhs, constants);
            update_constants(flat, lhs, rhs, *nba, constants);
            changed
        }
        _ => {
            constants.clear();
            false
        }
    }
}

fn update_constants(flat: &Flat, lhs: &Expr, rhs: &Expr, nba: bool, constants: &mut Constants) {
    let mut written = Vec::new();
    lhs.collect_sigs(&mut written);
    for sid in written {
        constants.remove(&sid);
    }
    if nba {
        return;
    }
    let Expr::Sig(sid) = lhs else {
        return;
    };
    if let Some(value) = literal_for(flat, rhs) {
        constants.insert(*sid, value);
    }
}

fn fold_expr(flat: &Flat, e: &mut Expr, constants: &Constants) -> bool {
    match e {
        Expr::Replicate { count, e: inner } => fold_replicate(flat, count, inner, constants),
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::ToInt(e)
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. }
        | Expr::Stream { e, .. } => fold_expr(flat, e, constants),
        Expr::Bin { l, r, .. } => {
            let left = fold_expr(flat, l, constants);
            let right = fold_expr(flat, r, constants);
            let changed = left | right;
            fold_known_mixed_bitwise(flat, e) || changed
        }
        Expr::Cond { c, t, e } => {
            let cond = fold_expr(flat, c, constants);
            let then = fold_expr(flat, t, constants);
            let els = fold_expr(flat, e, constants);
            cond | then | els
        }
        Expr::Concat(parts) | Expr::Call { args: parts, .. } => {
            let mut changed = false;
            for part in parts {
                changed |= fold_expr(flat, part, constants);
            }
            changed
        }
        Expr::Sel { e, msb, lsb } => {
            let base = fold_expr(flat, e, constants);
            let high = fold_expr(flat, msb, constants);
            let low = fold_expr(flat, lsb, constants);
            base | high | low
        }
        Expr::Idx { e, i } => {
            let base = fold_expr(flat, e, constants);
            let index = fold_expr(flat, i, constants);
            base | index
        }
        _ => false,
    }
}

fn fold_known_mixed_bitwise(flat: &Flat, e: &mut Expr) -> bool {
    let Expr::Bin { op, l, r } = e else {
        return false;
    };
    if !matches!(*op, BinOp::BAnd | BinOp::BOr | BinOp::BXor)
        || super::check::expr_signed(flat, l)
        || super::check::expr_signed(flat, r)
        || super::expr::expr_width(flat, l) == super::expr::expr_width(flat, r)
    {
        return false;
    }
    let (Expr::Lit(left), Expr::Lit(right)) = (l.as_ref(), r.as_ref()) else {
        return false;
    };
    if !left.is_known() || !right.is_known() || left.real || right.real {
        return false;
    }
    let value = left.binop(*op, right);
    if !value.is_known() || value.real || value.width() > 64 {
        return false;
    }
    *e = Expr::Lit(value);
    true
}

fn fold_replicate(flat: &Flat, count: &mut Expr, inner: &mut Expr, constants: &Constants) -> bool {
    let mut changed = fold_expr(flat, inner, constants);
    changed |= fold_expr(flat, count, constants);
    if let Some(value) = fold_count(flat, count, constants) {
        *count = value;
        changed = true;
    }
    changed
}

fn fold_count(flat: &Flat, count: &Expr, constants: &Constants) -> Option<Expr> {
    let mut substituted = count.clone();
    if !substitute(&mut substituted, constants) {
        return None;
    }
    literal_for(flat, &substituted)
}

pub(super) fn substitute(e: &mut Expr, constants: &Constants) -> bool {
    match e {
        Expr::Sig(sid) => {
            if let Some(value) = constants.get(sid) {
                *e = value.clone();
                true
            } else {
                false
            }
        }
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::ToInt(e)
        | Expr::Resize { e, .. }
        | Expr::Stream { e, .. } => substitute(e, constants),
        Expr::Bin { l, r, .. } => {
            let left = substitute(l, constants);
            let right = substitute(r, constants);
            left | right
        }
        Expr::Cond { c, t, e } => {
            let cond = substitute(c, constants);
            let then = substitute(t, constants);
            let els = substitute(e, constants);
            cond | then | els
        }
        Expr::Concat(parts) | Expr::Call { args: parts, .. } => {
            let mut changed = false;
            for part in parts {
                changed |= substitute(part, constants);
            }
            changed
        }
        Expr::Sel { e, msb, lsb } => {
            let base = substitute(e, constants);
            let high = substitute(msb, constants);
            let low = substitute(lsb, constants);
            base | high | low
        }
        Expr::Idx { e, i } => {
            let base = substitute(e, constants);
            let index = substitute(i, constants);
            base | index
        }
        _ => false,
    }
}

pub(super) fn literal_for(flat: &Flat, e: &Expr) -> Option<Expr> {
    if super::const_abs::contains_nonfolder(e) {
        return None;
    }
    let value = super::expr::const_eval(e)?;
    let width = super::expr::expr_width(flat, e);
    if width == 0 || width > 64 {
        return None;
    }
    let value = u64::try_from(value).ok()?;
    if width < 64 && value >= (1u64 << width) {
        return None;
    }
    Some(Expr::Lit(Value::from_u64(width, value)))
}
