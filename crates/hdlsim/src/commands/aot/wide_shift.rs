//! Exact low-bit rewriting for wide constant logical shifts.

use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, SigId, Stmt, Value};
use std::collections::BTreeSet;

fn four_state() -> bool {
    crate::commands::run_options().aot_4state
}

fn literal(index: usize) -> Expr {
    Expr::Lit(Value::from_u64(32, index as u64))
}

fn zero() -> Expr {
    Expr::Lit(Value::from_u64(1, 0))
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

fn source_bit(parts: &[Expr], widths: &[usize], position: u128) -> Option<Expr> {
    let mut offset = 0u128;
    for (part, &width) in parts.iter().zip(widths).rev() {
        let width = width as u128;
        if position < offset + width {
            let index = usize::try_from(position - offset).ok()?;
            return Some(Expr::Idx {
                e: Box::new(part.clone()),
                i: Box::new(literal(index)),
            });
        }
        offset += width;
    }
    None
}

fn source_position(op: BinOp, output: u128, count: u128, width: u128) -> Option<u128> {
    match op {
        BinOp::Shl => output.checked_sub(count),
        BinOp::Shr => output
            .checked_add(count)
            .filter(|position| *position < width),
        _ => None,
    }
}

fn shifted_bits(
    parts: &[Expr],
    widths: &[usize],
    op: BinOp,
    count: u128,
    target_width: usize,
) -> Option<Expr> {
    let base_width = widths.iter().sum::<usize>() as u128;
    let mut output = Vec::new();
    for bit in (0..target_width as u128).rev() {
        let expr = match source_position(op, bit, count, base_width) {
            Some(position) if position < base_width => source_bit(parts, widths, position)?,
            _ => zero(),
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
        op: op @ (BinOp::Shl | BinOp::Shr),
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
    let count = value.to_u64()? as u128;
    if super::expr::expr_width(flat, l) <= 128 {
        return None;
    }
    let Expr::Concat(parts) = l.as_ref() else {
        return None;
    };
    if !parts.iter().all(|part| flat_part(flat, part)) {
        return None;
    }
    if !four_state()
        && !parts
            .iter()
            .all(|part| part_sid(part).is_some_and(|sid| known.contains(&sid)))
    {
        return None;
    }
    let widths: Vec<usize> = parts
        .iter()
        .map(|part| super::expr::expr_width(flat, part))
        .collect();
    shifted_bits(parts, &widths, *op, count, signal.width)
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

fn update_known(lhs: &Expr, rhs: &Expr, nba: bool, known: &mut BTreeSet<SigId>, replaced: bool) {
    let mut targets = Vec::new();
    super::lhs::lhs_sig_ids(lhs, &mut targets);
    for sid in targets {
        known.remove(&sid);
    }
    if nba {
        return;
    }
    let Expr::Sig(sid) = lhs else {
        return;
    };
    let literal_known = matches!(rhs, Expr::Lit(value) if value.is_known());
    if replaced || literal_known {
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
            update_known(lhs, rhs, *nba, known, did_replace);
            did_replace
        }
        _ => rewrite_compound(flat, stmt, known),
    }
}

/// Rewrite wide constant logical shifts to exact target-bit selections.
pub(super) fn resolve(flat: &Flat) -> Option<Flat> {
    let mut rewritten = flat.clone();
    let mut changed = false;
    for proc in &mut rewritten.procs {
        changed |= rewrite_stmt(flat, &mut proc.body, &mut BTreeSet::new());
    }
    if four_state() {
        for assign in &mut rewritten.assigns {
            if let Some(expr) = replacement(flat, &assign.lhs, &assign.rhs, &BTreeSet::new()) {
                assign.rhs = expr;
                changed = true;
            }
        }
    }
    changed.then_some(rewritten)
}

#[cfg(test)]
mod tests {
    use super::source_position;
    use hdl_ir::value::BinOp;

    #[test]
    fn logical_sources_include_zero_fill_boundaries() {
        assert_eq!(source_position(BinOp::Shl, 0, 1, 130), None);
        assert_eq!(source_position(BinOp::Shl, 1, 1, 130), Some(0));
        assert_eq!(source_position(BinOp::Shr, 128, 1, 130), Some(129));
        assert_eq!(source_position(BinOp::Shr, 129, 1, 130), None);
        assert_eq!(source_position(BinOp::Shr, 0, u128::MAX, 130), None);
    }
}
