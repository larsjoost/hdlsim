//! Read-only uplevel detection for function bodies.
//!
//! Extracted from `body.rs` to keep that module under the 600-line
//! standard. See `read_only_uplevel` for the contract.

use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::{Expr, SigId, Stmt};

use super::body::walk_stmts;

/// Returns the subset of `f.uplevel` pairs whose shadow slot is never
/// written in the function body (read-only uplevel). Read-only uplevel is
/// compatible with `&self` function methods: the shadow slot value is
/// seeded as an extra call argument, no write-back needed. Write uplevel
/// requires `&mut self` and stays out of the subset.
///
/// Real-typed enclosing signals are excluded: the AOT passes
/// `self.sig[enclosing]` (raw bits) as the shadow value, but real-typed
/// slot reads in the function body decode through the f64 pipeline, so the
/// raw-bits pass would miscompile. Real uplevel needs dedicated handling.
///
/// Walks the body looking for assignments whose LHS references an uplevel
/// shadow slot. Also treats `ProcContAssign` and `AssignDelayed` LHS as
/// writes. Nested function calls are not followed — a callee writing an
/// uplevel slot of the caller is out of scope for this proof (the callee's
/// own uplevel list would need to include it).
pub(super) fn read_only_uplevel(flat: &Flat, f: &FlatFunc) -> Vec<(SigId, SigId)> {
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
        .filter(|&(shadow, enclosing)| {
            !written_slots.contains(&shadow) && !super::super::real::sig_is_real(flat, enclosing)
        })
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

/// Mark uplevel shadow slots as pre-written (seeded at call time from
/// enclosing flat signals). For procedures, ALL uplevel slots are seeded
/// (write uplevel uses tuple return for write-back); for functions, only
/// read-only slots are seeded.
pub(super) fn mark_uplevel_prewritten(
    flat: Option<(&Flat, usize)>,
    f: &FlatFunc,
    is_procedure: bool,
    written: &mut [u128],
) {
    let Some((flat, _)) = flat else {
        return;
    };
    let slots: Vec<SigId> = if is_procedure {
        f.uplevel.iter().map(|&(shadow, _)| shadow).collect()
    } else {
        read_only_uplevel(flat, f)
            .iter()
            .map(|&(shadow, _)| shadow)
            .collect()
    };
    for shadow in slots {
        let idx = shadow as usize;
        if idx < written.len() {
            written[idx] = u128::MAX;
        }
    }
}
