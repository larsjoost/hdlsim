//! Narrow multi-driver proof for delayed whole-signal assignments.
//!
//! The interpreter keeps the latest procedural driver for a resolved signal.
//! For the ieee `resolved` function, one known 0/1 driver is the identity.
//! AOT's last-write-wins event path therefore matches when every driver is a
//! known constant-delay assignment executed from time zero at a distinct
//! positive time. Continuous, immediate, partial, dynamic, and same-time
//! drivers retain the general fallback.

use hdl_ir::elab::{Flat, FlatProc};
use hdl_ir::{Expr, SigId, Stmt};
use std::collections::BTreeSet;

type Range = (SigId, u32, u32);

/// Whether all writers overlapping `target` satisfy the latest-driver proof.
pub(super) fn resolved_only(flat: &Flat, target: &Range) -> bool {
    let sig = &flat.signals[target.0 as usize];
    if sig.res_fn.as_deref() != Some("resolved") || !whole_target(flat, target) {
        return false;
    }
    if flat.assigns.iter().any(|assign| {
        let mut driven = Vec::new();
        super::driven_bits::expr_driven_ranges(flat, &assign.lhs, &mut driven);
        driven
            .iter()
            .any(|range| super::driven_bits::ranges_overlap(target, range))
    }) {
        return false;
    }
    let mut delays = BTreeSet::new();
    flat.procs
        .iter()
        .all(|proc| process_ok(flat, proc, target, &mut delays))
}

fn whole_target(flat: &Flat, target: &Range) -> bool {
    u32::try_from(super::const_mem::mem_flat_width(flat, target.0))
        .is_ok_and(|width| target.1 == 0 && target.2 == width)
}

fn process_ok(flat: &Flat, proc: &FlatProc, target: &Range, delays: &mut BTreeSet<u128>) -> bool {
    let mut all = Vec::new();
    super::driven_bits::stmt_driven_ranges(flat, &proc.body, &mut all);
    all.retain(|range| super::driven_bits::ranges_overlap(target, range));
    if all.is_empty() {
        return true;
    }
    if all.len() != 1 || all[0] != *target {
        return false;
    }
    let mut delayed = Vec::new();
    known_delayed_ranges(flat, &proc.body, &mut delayed);
    delayed.retain(|range| super::driven_bits::ranges_overlap(target, range));
    if delayed != all {
        return false;
    }
    initial_delay(flat, proc, target).is_some_and(|delay| delays.insert(delay))
}

fn known_delayed_ranges(flat: &Flat, stmt: &Stmt, out: &mut Vec<Range>) {
    super::delayed::walk_stmt(stmt, &mut |stmt| {
        let Stmt::AssignDelayed {
            lhs, rhs, delay, ..
        } = stmt
        else {
            return;
        };
        if known_delay(rhs, delay).is_some() {
            super::driven_bits::expr_driven_ranges(flat, lhs, out);
        }
    });
}

fn initial_delay(flat: &Flat, proc: &FlatProc, target: &Range) -> Option<u128> {
    if !proc.initial {
        return None;
    }
    let Stmt::AssignDelayed {
        lhs, rhs, delay, ..
    } = first_stmt(&proc.body)?
    else {
        return None;
    };
    let mut driven = Vec::new();
    super::driven_bits::expr_driven_ranges(flat, lhs, &mut driven);
    if !driven
        .iter()
        .any(|range| super::driven_bits::ranges_overlap(target, range))
    {
        return None;
    }
    known_delay(rhs, delay)
}

fn first_stmt(stmt: &Stmt) -> Option<&Stmt> {
    match stmt {
        Stmt::Spanned { inner, .. } => first_stmt(inner),
        Stmt::Block(stmts) => stmts.first().and_then(first_stmt),
        _ => Some(stmt),
    }
}

fn known_delay(rhs: &Expr, delay: &Expr) -> Option<u128> {
    super::expr::const_eval(rhs)?;
    super::expr::const_eval(delay).filter(|delay| *delay > 0)
}
