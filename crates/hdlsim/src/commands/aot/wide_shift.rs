//! Exact low-bit rewriting for wide constant logical shifts.

use hdl_ir::elab::Flat;
use hdl_ir::ir::SigKind;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, SigId, Stmt, Value};
use std::collections::{BTreeMap, BTreeSet};

fn four_state() -> bool {
    crate::commands::run_options().aot_4state
}

#[derive(Default)]
struct Facts {
    known: BTreeSet<SigId>,
    values: BTreeMap<SigId, u128>,
    preserve: bool,
}

impl Facts {
    fn new(preserve: bool) -> Self {
        Self {
            preserve,
            ..Self::default()
        }
    }

    fn child(&self) -> Self {
        Self::new(self.preserve)
    }

    fn clear(&mut self) {
        self.known.clear();
        self.values.clear();
    }
}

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
        BinOp::Shr | BinOp::Sar => output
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
            _ if op == BinOp::Sar => source_bit(parts, widths, base_width - 1)?,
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

fn shift_count(flat: &Flat, e: &Expr, facts: &Facts) -> Option<u128> {
    match e {
        Expr::Lit(value) if value.is_known() && value.width() <= 64 => {
            Some(value.to_u64()? as u128)
        }
        Expr::Sig(sid) if flat.signals.get(*sid as usize)?.width <= 64 => {
            facts.values.get(sid).copied()
        }
        _ => None,
    }
}

fn replacement(flat: &Flat, lhs: &Expr, rhs: &Expr, facts: &Facts) -> Option<Expr> {
    let Expr::Sig(sid) = lhs else {
        return None;
    };
    let signal = flat.signals.get(*sid as usize)?;
    if signal.mem.is_some() || signal.width == 0 || signal.width > 128 {
        return None;
    }
    let Expr::Bin {
        op: op @ (BinOp::Shl | BinOp::Shr | BinOp::Sar),
        l,
        r,
    } = rhs
    else {
        return None;
    };
    let count = shift_count(flat, r, facts)?;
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
            .all(|part| part_sid(part).is_some_and(|sid| facts.known.contains(&sid)))
    {
        return None;
    }
    let widths: Vec<usize> = parts
        .iter()
        .map(|part| super::expr::expr_width(flat, part))
        .collect();
    shifted_bits(parts, &widths, *op, count, signal.width)
}

fn rewrite_delay(flat: &Flat, stmt: &mut Stmt, facts: &mut Facts) -> bool {
    let preserve = facts.preserve;
    let changed = if preserve {
        rewrite_stmt(flat, stmt, facts)
    } else {
        rewrite_stmt(flat, stmt, &mut facts.child())
    };
    if !preserve {
        facts.clear();
    }
    changed
}

fn rewrite_compound(flat: &Flat, stmt: &mut Stmt, facts: &mut Facts) -> bool {
    match stmt {
        Stmt::If { then, els, .. } => {
            let changed = rewrite_stmt(flat, then, &mut facts.child());
            let else_changed = els
                .as_deref_mut()
                .is_some_and(|e| rewrite_stmt(flat, e, &mut facts.child()));
            facts.clear();
            changed || else_changed
        }
        Stmt::Case { items, default, .. } => {
            let mut changed = false;
            for (_, body) in items {
                changed |= rewrite_stmt(flat, body, &mut facts.child());
            }
            changed |= default
                .as_deref_mut()
                .is_some_and(|body| rewrite_stmt(flat, body, &mut facts.child()));
            facts.clear();
            changed
        }
        Stmt::For {
            init, step, body, ..
        } => {
            let init_changed = rewrite_stmt(flat, init, &mut facts.child());
            let step_changed = rewrite_stmt(flat, step, &mut facts.child());
            let body_changed = rewrite_stmt(flat, body, &mut facts.child());
            facts.clear();
            init_changed || step_changed || body_changed
        }
        Stmt::Delay { stmt, .. } | Stmt::Wait { body: stmt, .. } => {
            rewrite_delay(flat, stmt, facts)
        }
        Stmt::Repeat { body, .. } => {
            let changed = rewrite_stmt(flat, body, &mut facts.child());
            facts.clear();
            changed
        }
        _ => {
            facts.clear();
            false
        }
    }
}

fn preserved_bit_write(flat: &Flat, lhs: &Expr, rhs: &Expr, facts: &Facts) -> Option<SigId> {
    let Expr::Idx { e, i } = lhs else {
        return None;
    };
    let Expr::Sig(sid) = e.as_ref() else {
        return None;
    };
    let index = super::expr::const_eval(i)?;
    (facts.known.contains(sid)
        && known_expr(rhs)
        && flat
            .signals
            .get(*sid as usize)
            .is_some_and(|signal| signal.mem.is_none() && index < signal.width as u128))
    .then_some(*sid)
}

fn remove_targets(lhs: &Expr, facts: &mut Facts) {
    let mut targets = Vec::new();
    super::lhs::lhs_sig_ids(lhs, &mut targets);
    for sid in targets {
        facts.known.remove(&sid);
        facts.values.remove(&sid);
    }
}

fn assigned_value(flat: &Flat, sid: SigId, rhs: &Expr) -> Option<u128> {
    if !known_expr(rhs) {
        return None;
    }
    let width = flat.signals.get(sid as usize)?.width;
    if width == 0 || width > 64 {
        return None;
    }
    let value = super::expr::const_eval(rhs)?;
    let mask = if width == 64 {
        u64::MAX as u128
    } else {
        (1u128 << width) - 1
    };
    Some(value & mask)
}

fn update_facts(flat: &Flat, lhs: &Expr, rhs: &Expr, nba: bool, facts: &mut Facts, replaced: bool) {
    if !nba {
        if let Some(sid) = preserved_bit_write(flat, lhs, rhs, facts) {
            facts.values.remove(&sid);
            return;
        }
    }
    remove_targets(lhs, facts);
    if nba {
        return;
    }
    let Expr::Sig(sid) = lhs else {
        return;
    };
    if replaced || known_expr(rhs) {
        facts.known.insert(*sid);
    }
    if let Some(value) = assigned_value(flat, *sid, rhs) {
        facts.values.insert(*sid, value);
    }
}

fn rewrite_stmt(flat: &Flat, stmt: &mut Stmt, facts: &mut Facts) -> bool {
    match stmt {
        Stmt::Spanned { inner, .. } => rewrite_stmt(flat, inner, facts),
        Stmt::Block(stmts) => {
            let mut changed = false;
            for stmt in stmts {
                changed |= rewrite_stmt(flat, stmt, facts);
            }
            changed
        }
        Stmt::Assign { lhs, rhs, nba } => {
            let replaced = replacement(flat, lhs, rhs, facts);
            let did_replace = replaced.is_some();
            if let Some(expr) = replaced {
                *rhs = expr;
            }
            update_facts(flat, lhs, rhs, *nba, facts, did_replace);
            did_replace
        }
        Stmt::Null => false,
        _ => rewrite_compound(flat, stmt, facts),
    }
}

fn isolated_process(flat: &Flat) -> bool {
    flat.procs.len() == 1
        && flat.assigns.is_empty()
        && flat.functions.is_empty()
        && flat
            .signals
            .iter()
            .all(|signal| signal.kind == SigKind::Wire && signal.mem.is_none())
}

/// Rewrite wide constant logical and arithmetic shifts to target-bit selections.
pub(super) fn resolve(flat: &Flat) -> Option<Flat> {
    let mut rewritten = flat.clone();
    let mut changed = false;
    let preserve = isolated_process(flat);
    for proc in &mut rewritten.procs {
        changed |= rewrite_stmt(flat, &mut proc.body, &mut Facts::new(preserve));
    }
    if four_state() {
        for assign in &mut rewritten.assigns {
            if let Some(expr) = replacement(flat, &assign.lhs, &assign.rhs, &Facts::default()) {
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
        assert_eq!(source_position(BinOp::Sar, 128, 1, 130), Some(129));
        assert_eq!(source_position(BinOp::Shr, 0, u128::MAX, 130), None);
    }
}
