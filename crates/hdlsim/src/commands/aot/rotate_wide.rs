//! Known-source rewriting for the kernel's wide rotate semantics.

use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, SigId, Stmt, Value};
use std::collections::BTreeSet;

fn literal(index: usize) -> Expr {
    Expr::Lit(Value::from_u64(32, index as u64))
}

fn zero() -> Expr {
    Expr::Lit(Value::from_u64(1, 0))
}

fn known_expr(e: &Expr) -> bool {
    match e {
        Expr::Lit(value) => value.is_known(),
        Expr::Signed(e) | Expr::Resize { e, .. } => known_expr(e),
        Expr::Concat(parts) => parts.iter().all(known_expr),
        _ => false,
    }
}

fn part_sid(part: &Expr) -> Option<SigId> {
    let Expr::Sig(sid) = part else {
        return None;
    };
    Some(*sid)
}

fn flat_part(flat: &Flat, part: &Expr) -> bool {
    let Some(sid) = part_sid(part) else {
        return false;
    };
    flat.signals
        .get(sid as usize)
        .is_some_and(|signal| signal.mem.is_none() && !super::wide::is_wide(flat, sid))
}

fn source_bit(parts: &[Expr], widths: &[usize], position: usize) -> Option<Expr> {
    let mut offset = 0usize;
    for (part, &width) in parts.iter().zip(widths).rev() {
        if position < offset + width {
            return Some(Expr::Idx {
                e: Box::new(part.clone()),
                i: Box::new(literal(position - offset)),
            });
        }
        offset += width;
    }
    None
}

fn rotate_position(op: BinOp, output: usize, count: usize) -> Option<usize> {
    match op {
        BinOp::Rol => Some((output + 64 - count) % 64),
        BinOp::Ror => Some((output + count) % 64),
        _ => None,
    }
}

fn rotated_bits(
    parts: &[Expr],
    widths: &[usize],
    op: BinOp,
    count: usize,
    target_width: usize,
) -> Option<Expr> {
    let mut output = Vec::new();
    for bit in (0..target_width).rev() {
        let expr = if bit >= 64 {
            zero()
        } else {
            let position = rotate_position(op, bit, count)?;
            source_bit(parts, widths, position)?
        };
        output.push(expr);
    }
    Some(if output.len() == 1 {
        output.pop()?
    } else {
        Expr::Concat(output)
    })
}

fn replacement(flat: &Flat, lhs: &Expr, rhs: &Expr, known: &BTreeSet<SigId>) -> Option<Expr> {
    let Expr::Sig(sid) = lhs else {
        return None;
    };
    let signal = flat.signals.get(*sid as usize)?;
    if signal.mem.is_some() || signal.width == 0 || signal.width > 128 {
        return None;
    }
    let Expr::Bin {
        op: op @ (BinOp::Rol | BinOp::Ror),
        l,
        r,
    } = rhs
    else {
        return None;
    };
    let Expr::Lit(value) = r.as_ref() else {
        return None;
    };
    if !value.is_known() || value.width() > 64 {
        return None;
    }
    let count = (value.to_u64()? as u32) as usize % 64;
    if super::expr::expr_width(flat, l) <= 128 {
        return None;
    }
    let Expr::Concat(parts) = l.as_ref() else {
        return None;
    };
    if !parts.iter().all(|part| flat_part(flat, part))
        || !parts
            .iter()
            .all(|part| part_sid(part).is_some_and(|sid| known.contains(&sid)))
    {
        return None;
    }
    let widths: Vec<usize> = parts
        .iter()
        .map(|part| super::expr::expr_width(flat, part))
        .collect();
    rotated_bits(parts, &widths, *op, count, signal.width)
}

fn rewrite_compound(flat: &Flat, stmt: &mut Stmt, known: &mut BTreeSet<SigId>) -> bool {
    match stmt {
        Stmt::If { then, els, .. } => {
            let changed = rewrite_stmt(flat, then, &mut BTreeSet::new());
            let else_changed = els
                .as_deref_mut()
                .is_some_and(|e| rewrite_stmt(flat, e, &mut BTreeSet::new()));
            known.clear();
            changed || else_changed
        }
        Stmt::Case { items, default, .. } => {
            let mut changed = false;
            for (_, body) in items {
                changed |= rewrite_stmt(flat, body, &mut BTreeSet::new());
            }
            changed |= default
                .as_deref_mut()
                .is_some_and(|body| rewrite_stmt(flat, body, &mut BTreeSet::new()));
            known.clear();
            changed
        }
        Stmt::For {
            init, step, body, ..
        } => {
            let init_changed = rewrite_stmt(flat, init, &mut BTreeSet::new());
            let step_changed = rewrite_stmt(flat, step, &mut BTreeSet::new());
            let body_changed = rewrite_stmt(flat, body, &mut BTreeSet::new());
            known.clear();
            init_changed || step_changed || body_changed
        }
        Stmt::Delay { stmt, .. }
        | Stmt::Wait { body: stmt, .. }
        | Stmt::Repeat { body: stmt, .. } => {
            let changed = rewrite_stmt(flat, stmt, &mut BTreeSet::new());
            known.clear();
            changed
        }
        _ => {
            known.clear();
            false
        }
    }
}

fn remove_targets(lhs: &Expr, known: &mut BTreeSet<SigId>) {
    let mut targets = Vec::new();
    super::lhs::lhs_sig_ids(lhs, &mut targets);
    for sid in targets {
        known.remove(&sid);
    }
}

fn preserve_bit_write(flat: &Flat, lhs: &Expr, rhs: &Expr, known: &BTreeSet<SigId>) -> bool {
    let Expr::Idx { e, i } = lhs else {
        return false;
    };
    let Expr::Sig(sid) = e.as_ref() else {
        return false;
    };
    let Some(index) = super::expr::const_eval(i) else {
        return false;
    };
    known.contains(sid)
        && known_expr(rhs)
        && flat
            .signals
            .get(*sid as usize)
            .is_some_and(|signal| signal.mem.is_none() && index < signal.width as u128)
}

fn update_known(
    flat: &Flat,
    lhs: &Expr,
    rhs: &Expr,
    nba: bool,
    known: &mut BTreeSet<SigId>,
    replaced: bool,
) {
    if !nba && preserve_bit_write(flat, lhs, rhs, known) {
        return;
    }
    remove_targets(lhs, known);
    if nba {
        return;
    }
    let Expr::Sig(sid) = lhs else {
        return;
    };
    if replaced || known_expr(rhs) {
        known.insert(*sid);
    }
}

fn rewrite_stmt(flat: &Flat, stmt: &mut Stmt, known: &mut BTreeSet<SigId>) -> bool {
    match stmt {
        Stmt::Spanned { inner, .. } => rewrite_stmt(flat, inner, known),
        Stmt::Block(stmts) => {
            let mut changed = false;
            for stmt in stmts {
                changed |= rewrite_stmt(flat, stmt, known);
            }
            changed
        }
        Stmt::Assign { lhs, rhs, nba } => {
            let replaced = replacement(flat, lhs, rhs, known);
            let did_replace = replaced.is_some();
            if let Some(expr) = replaced {
                *rhs = expr;
            }
            update_known(flat, lhs, rhs, *nba, known, did_replace);
            did_replace
        }
        _ => rewrite_compound(flat, stmt, known),
    }
}

/// Rewrite proven-known wide rotates to exact low-64 bit selections.
pub(super) fn resolve(flat: &Flat) -> Option<Flat> {
    let mut rewritten = flat.clone();
    let mut changed = false;
    for proc in &mut rewritten.procs {
        changed |= rewrite_stmt(flat, &mut proc.body, &mut BTreeSet::new());
    }
    changed.then_some(rewritten)
}

#[cfg(test)]
mod tests {
    use super::{known_expr, rotate_position};
    use hdl_ir::value::BinOp;
    use hdl_ir::{Expr, Value};

    #[test]
    fn rotate_wrap_and_known_aggregates_are_exact() {
        assert_eq!(rotate_position(BinOp::Rol, 0, 1), Some(63));
        assert_eq!(rotate_position(BinOp::Rol, 1, 1), Some(0));
        assert_eq!(rotate_position(BinOp::Ror, 0, 1), Some(1));
        let known = Expr::Concat(vec![Expr::Resize {
            e: Box::new(Expr::Lit(Value::from_u64(1, 1))),
            width: 1,
            signed: false,
        }]);
        assert!(known_expr(&known));
        let unknown = Expr::Lit(Value::x(1));
        assert!(!known_expr(&unknown));
    }
}
