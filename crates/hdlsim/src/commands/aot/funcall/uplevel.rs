//! Uplevel shadow detection for subprogram bodies.
//!
//! Extracted from `body.rs` to keep that module under the 600-line
//! standard. See `read_only_uplevel` for the read-only subset contract.

use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::{Expr, SigId, Stmt};

use super::body::walk_stmts;

/// Returns the subset of `f.uplevel` pairs whose shadow slot is never
/// written in the body. Procedures use the complement for tuple write-back;
/// functions make written shadows mutable frame parameters instead.
///
/// Walks the body looking for assignments whose LHS references an uplevel
/// shadow slot. Also treats `ProcContAssign` and `AssignDelayed` LHS as
/// writes. Nested function calls are not followed — a callee writing an
/// uplevel slot of the caller is out of scope for this proof (the callee's
/// own uplevel list would need to include it).
pub(super) fn read_only_uplevel(_flat: &Flat, f: &FlatFunc) -> Vec<(SigId, SigId)> {
    if f.uplevel.is_empty() {
        return Vec::new();
    }
    let shadow_slots: std::collections::BTreeSet<SigId> =
        f.uplevel.iter().map(|&(shadow, _)| shadow).collect();
    let mut written_slots: std::collections::BTreeSet<SigId> = std::collections::BTreeSet::new();
    walk_stmts(&f.body, &mut |s| {
        let lhs = match s {
            Stmt::Assign { lhs, .. } | Stmt::AssignDelayed { lhs, .. } => Some(lhs),
            Stmt::ProcContAssign { lhs, .. } => Some(lhs),
            _ => None,
        };
        if let Some(lhs) = lhs {
            collect_lhs_slots(lhs, &shadow_slots, &mut written_slots);
        }
    });
    f.uplevel
        .iter()
        .copied()
        .filter(|&(shadow, _)| !written_slots.contains(&shadow))
        .collect()
}

/// Collect uplevel shadow slot IDs referenced by an assignment LHS.
/// Handles bare slots, part-selects, bit-selects, and concatenations.
fn collect_lhs_slots(
    e: &Expr,
    shadow_slots: &std::collections::BTreeSet<SigId>,
    out: &mut std::collections::BTreeSet<SigId>,
) {
    match e {
        Expr::Sig(sid) => {
            if shadow_slots.contains(sid) {
                out.insert(*sid);
            }
        }
        Expr::Sel { e, .. } | Expr::Idx { e, .. } => collect_lhs_slots(e, shadow_slots, out),
        Expr::Concat(parts) => {
            for p in parts {
                collect_lhs_slots(p, shadow_slots, out);
            }
        }
        _ => {}
    }
}

/// Mark every uplevel shadow slot as pre-written (seeded at call time from
/// its enclosing object). Function writes stay in these frame cells.
pub(super) fn mark_uplevel_prewritten(
    flat: Option<(&Flat, usize)>,
    f: &FlatFunc,
    written: &mut [u128],
) {
    if flat.is_none() {
        return;
    }
    for &(shadow, _) in &f.uplevel {
        let idx = shadow as usize;
        if idx < written.len() {
            written[idx] = u128::MAX;
        }
    }
}
