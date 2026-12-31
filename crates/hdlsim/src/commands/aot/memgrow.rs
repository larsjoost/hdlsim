//! Static packed-storage growth for constant out-of-range delayed writes.
//!
//! The interpreter grows a memory when an indexed write lands beyond its
//! declared depth. When every observation is a constant element access and
//! the grown image fits the packed AOT word, reserving the maximum required
//! depth up front has the same element values: new words start as X and the
//! first write replaces them. Admission is limited to one new word with known
//! initial contents and known constant write data, so delayed-write X masks
//! cannot erase unrelated unknowns. Whole-array observations retain the
//! fallback because their declared depth changes only when the growth write
//! lands.

use super::delayed;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, Sens, ShapeBind, SigId, Stmt, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Refs {
    sigs: usize,
    indices: usize,
    bad: bool,
}

/// Reserve packed words for constant delayed memory growth when all uses
/// are element-only. Returns `None` when the original `Flat` must be kept.
pub(super) fn resolve(flat: &Flat) -> Option<Flat> {
    let targets = growth_targets(flat);
    if targets.is_empty()
        || !growth_init_ok(flat, &targets)
        || targets
            .keys()
            .any(|&sid| !element_only(flat, sid, &targets))
    {
        return None;
    }
    let mut rewritten = flat.clone();
    for (&sid, &new_depth) in &targets {
        let sig = &mut rewritten.signals[sid as usize];
        let old_depth = sig.mem.unwrap_or(0);
        let added = (new_depth - old_depth) * sig.width.max(1);
        sig.mem = Some(new_depth);
        if let Some(init) = sig.init.take() {
            sig.init = Some(Value::concat(&[init, Value::x(added)]));
        }
    }
    Some(rewritten)
}

fn growth_targets(flat: &Flat) -> BTreeMap<SigId, usize> {
    let mut targets = BTreeMap::new();
    let mut invalid = BTreeSet::new();
    for proc in &flat.procs {
        delayed::walk_stmt(&proc.body, &mut |stmt| {
            collect_target(flat, stmt, &mut targets, &mut invalid);
        });
    }
    targets.retain(|sid, _| !invalid.contains(sid));
    targets
}

fn collect_target(
    flat: &Flat,
    stmt: &Stmt,
    targets: &mut BTreeMap<SigId, usize>,
    invalid: &mut BTreeSet<SigId>,
) {
    let Stmt::AssignDelayed {
        lhs: Expr::Idx { e, i },
        rhs,
        ..
    } = stmt
    else {
        return;
    };
    let Expr::Sig(sid) = e.as_ref() else {
        return;
    };
    let Some(index) = super::expr::const_eval(i) else {
        return;
    };
    let Some(sig) = flat.signals.get(*sid as usize) else {
        return;
    };
    let Some(depth) = sig.mem else {
        return;
    };
    if index < depth as u128 || invalid.contains(sid) {
        return;
    }
    if super::expr::const_eval(rhs).is_none() {
        invalid.insert(*sid);
        targets.remove(sid);
        return;
    }
    let Some(new_depth) = usize::try_from(index)
        .ok()
        .and_then(|value| value.checked_add(1))
    else {
        invalid.insert(*sid);
        targets.remove(sid);
        return;
    };
    if new_depth != depth.saturating_add(1) || new_depth.saturating_mul(sig.width.max(1)) > 128 {
        invalid.insert(*sid);
        targets.remove(sid);
        return;
    }
    targets
        .entry(*sid)
        .and_modify(|old| *old = (*old).max(new_depth))
        .or_insert(new_depth);
}

fn growth_init_ok(flat: &Flat, targets: &BTreeMap<SigId, usize>) -> bool {
    targets.keys().all(|&sid| {
        let sig = &flat.signals[sid as usize];
        let old_width = sig.mem.unwrap_or(0).saturating_mul(sig.width.max(1));
        sig.real_ranges.is_empty()
            && sig
                .init
                .as_ref()
                .is_some_and(|init| init.width() == old_width && init.is_known() && !init.real)
    })
}

fn element_only(flat: &Flat, sid: SigId, targets: &BTreeMap<SigId, usize>) -> bool {
    if flat.index_enums.contains_key(&sid) {
        return false;
    }
    if flat
        .functions
        .iter()
        .any(|f| f.uplevel.iter().any(|&(_, enclosing)| enclosing == sid))
    {
        return false;
    }
    let mut refs = Refs::default();
    for assign in &flat.assigns {
        scan_expr(&assign.lhs, sid, &mut refs, true, false);
        scan_expr(&assign.rhs, sid, &mut refs, false, false);
    }
    for proc in &flat.procs {
        scan_sens(&proc.sens, sid, &mut refs);
        delayed::walk_stmt(&proc.body, &mut |stmt| {
            scan_stmt(stmt, sid, &mut refs, targets);
        });
    }
    for (_, width, init) in &flat.proc_dyn_locals {
        scan_expr(width, sid, &mut refs, false, false);
        if let Some(init) = init {
            scan_expr(init, sid, &mut refs, false, false);
        }
    }
    !refs.bad && refs.sigs == refs.indices
}

fn scan_sens(sens: &Sens, sid: SigId, refs: &mut Refs) {
    match sens {
        Sens::All => refs.bad = true,
        Sens::List(edges) => scan_edges(edges, sid, refs),
    }
}

fn scan_edges(edges: &[hdl_ir::Edge], sid: SigId, refs: &mut Refs) {
    for edge in edges {
        if edge.sig == sid {
            refs.bad = true;
        }
        if let Some(iff) = &edge.iff {
            scan_expr(iff, sid, refs, false, false);
        }
    }
}

fn scan_stmt(stmt: &Stmt, sid: SigId, refs: &mut Refs, targets: &BTreeMap<SigId, usize>) {
    match stmt {
        Stmt::If { cond, .. } => scan_expr(cond, sid, refs, false, false),
        Stmt::Case { expr, items, .. } => {
            scan_expr(expr, sid, refs, false, false);
            for (choices, _) in items {
                for choice in choices {
                    scan_expr(choice, sid, refs, false, false);
                }
            }
        }
        Stmt::Assign { lhs, rhs, .. } => {
            scan_expr(lhs, sid, refs, true, false);
            scan_expr(rhs, sid, refs, false, false);
        }
        Stmt::AssignDelayed {
            lhs, rhs, delay, ..
        } => {
            let allow = growth_lhs(lhs, rhs, sid, targets);
            scan_expr(lhs, sid, refs, true, allow);
            scan_expr(rhs, sid, refs, false, false);
            scan_expr(delay, sid, refs, false, false);
        }
        Stmt::Wait { sens, .. } => scan_edges(sens, sid, refs),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => {
            scan_edges(sens, sid, refs);
            for expr in cond.iter().chain(timeout.iter()) {
                scan_expr(expr, sid, refs, false, false);
            }
        }
        Stmt::SysCall { args, shapes, .. } => {
            for arg in args {
                scan_expr(arg, sid, refs, false, false);
            }
            scan_shapes(shapes, sid, refs);
        }
        Stmt::For { cond, .. } => scan_expr(cond, sid, refs, false, false),
        Stmt::Repeat { count, .. } => scan_expr(count, sid, refs, false, false),
        Stmt::ExprStmt(expr) => scan_expr(expr, sid, refs, false, false),
        Stmt::Return(expr) => scan_expr(expr, sid, refs, false, false),
        Stmt::ProcContAssign { lhs, rhs } => {
            scan_expr(lhs, sid, refs, true, false);
            scan_expr(rhs, sid, refs, false, false);
        }
        Stmt::Deassign { lhs } => scan_expr(lhs, sid, refs, true, false),
        _ => {}
    }
}

fn growth_lhs(lhs: &Expr, rhs: &Expr, sid: SigId, targets: &BTreeMap<SigId, usize>) -> bool {
    let Expr::Idx { e, i } = lhs else {
        return false;
    };
    let Expr::Sig(base) = e.as_ref() else {
        return false;
    };
    if *base != sid {
        return false;
    }
    let Some(new_depth) = targets.get(&sid) else {
        return false;
    };
    super::expr::const_eval(i) == Some(new_depth.saturating_sub(1) as u128)
        && super::expr::const_eval(rhs).is_some()
}

fn scan_shapes(shapes: &[ShapeBind], sid: SigId, refs: &mut Refs) {
    for shape in shapes {
        scan_expr(&shape.lo, sid, refs, false, false);
        scan_expr(&shape.asc, sid, refs, false, false);
        for (lo, count) in &shape.dims {
            scan_expr(lo, sid, refs, false, false);
            scan_expr(count, sid, refs, false, false);
        }
    }
}

fn scan_expr(expr: &Expr, sid: SigId, refs: &mut Refs, write: bool, allow_oob: bool) {
    if write
        && !matches!(
            expr,
            Expr::Sig(_) | Expr::Sel { .. } | Expr::Idx { .. } | Expr::Concat(_)
        )
    {
        refs.bad = true;
    }
    match expr {
        Expr::Sig(found) if *found == sid => {
            refs.sigs += 1;
            if write {
                refs.bad = true;
            }
        }
        Expr::SigAttr { sig, .. } if *sig == sid => refs.bad = true,
        Expr::Idx { e, i } => scan_idx(e, i, sid, refs, write, allow_oob),
        Expr::Rising(inner) | Expr::Falling(inner) | Expr::Prev(inner) => {
            let before = refs.sigs;
            scan_expr(inner, sid, refs, false, false);
            if refs.sigs != before {
                refs.bad = true;
            }
        }
        Expr::Sel { e, msb, lsb } => {
            scan_expr(e, sid, refs, write, allow_oob);
            scan_expr(msb, sid, refs, false, false);
            scan_expr(lsb, sid, refs, false, false);
        }
        Expr::Concat(parts) => {
            for part in parts {
                scan_expr(part, sid, refs, write, allow_oob);
            }
        }
        _ => scan_children(expr, sid, refs),
    }
}

fn scan_idx(e: &Expr, i: &Expr, sid: SigId, refs: &mut Refs, write: bool, allow_oob: bool) {
    if let Expr::Sig(base) = e {
        if *base == sid {
            refs.sigs += 1;
            refs.indices += 1;
            if super::expr::const_eval(i).is_none() || (write && !allow_oob) {
                refs.bad = true;
            }
            scan_expr(i, sid, refs, false, false);
            return;
        }
    }
    scan_expr(e, sid, refs, write, allow_oob);
    scan_expr(i, sid, refs, false, false);
}

fn scan_children(expr: &Expr, sid: SigId, refs: &mut Refs) {
    match expr {
        Expr::Bin { l, r, .. } => {
            scan_expr(l, sid, refs, false, false);
            scan_expr(r, sid, refs, false, false);
        }
        Expr::Un { e, .. }
        | Expr::Stream { e, .. }
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. }
        | Expr::Signed(e) => scan_expr(e, sid, refs, false, false),
        Expr::Cond { c, t, e } => {
            scan_expr(c, sid, refs, false, false);
            scan_expr(t, sid, refs, false, false);
            scan_expr(e, sid, refs, false, false);
        }
        Expr::Call { args, shapes, .. } => {
            for arg in args {
                scan_expr(arg, sid, refs, false, false);
            }
            scan_shapes(shapes, sid, refs);
        }
        Expr::Replicate { count, e } => {
            scan_expr(count, sid, refs, false, false);
            scan_expr(e, sid, refs, false, false);
        }
        _ => {}
    }
}
