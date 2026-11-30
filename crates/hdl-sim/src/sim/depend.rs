//! The continuous-assign worklist index: static dependence extraction from
//! assign RHS trees, the signal→dependent-assigns adjacency, and the
//! wavefront builder that turns a set of changed signals into the assigns
//! to re-evaluate.
//!
//! The fixpoint sweep used to re-evaluate every assign in every pass even
//! though only the assigns reading a changed signal can produce a new
//! value; on large designs that is a 50–200× waste (a 3910-assign design
//! sweeping twice per delta to find 14 changes). The index is derived from
//! `flat` once and rebuilt lazily after checkpoint restore.
//!
//! Extraction is conservative by construction: only constructs whose
//! value-dependence is provable are classified; everything else (function
//! calls — impure functions, `$random`, `$now`; attributes — `'last_event`
//! and friends depend on time, not value) marks the assign *eager*, and an
//! eager assign re-evaluates in every wavefront exactly as the full sweep
//! did. False positives cost re-evals; false negatives would silently drop
//! updates, so nothing unproven is ever indexed.

use super::Simulator;
use hdl_ir::{Expr, SigId};

impl Simulator {
    /// Build the worklist index once. Lazily (re)run at every fixpoint
    /// entry: construction and checkpoint restore both leave it unbuilt,
    /// and `flat` never changes mid-run.
    pub(super) fn ensure_assign_index(&mut self) {
        if self.assign_index_built {
            return;
        }
        let n_sig = self.flat.signals.len();
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); n_sig];
        let mut eager: Vec<usize> = Vec::new();
        for (ai, a) in self.flat.assigns.iter().enumerate() {
            let mut sigs = Vec::new();
            if assign_input_sigs(&a.rhs, &mut sigs) {
                sigs.sort_unstable();
                sigs.dedup();
                for s in &sigs {
                    if (*s as usize) < n_sig {
                        dependents[*s as usize].push(ai);
                    }
                }
            } else {
                eager.push(ai);
            }
        }
        self.sig_dependents = dependents;
        self.assign_eager = eager;
        self.assign_index_built = true;
    }

    /// Fill `out` with the assign indexes to evaluate next, ascending and
    /// deduplicated: dependents of the changed signals, plus eager assigns.
    /// `all` short-circuits to every assign (first settle: initial values
    /// bypass `set_sig`, so nothing is marked dirty yet). The caller owns
    /// `out` (the kernel's `wave_scratch`), so a fixpoint does not allocate
    /// a fresh Vec per wavefront.
    pub(super) fn fill_wavefront(&self, dirty: &[SigId], all: bool, out: &mut Vec<usize>) {
        out.clear();
        if all {
            out.extend(0..self.flat.assigns.len());
            return;
        }
        for &s in dirty {
            if (s as usize) < self.sig_dependents.len() {
                out.extend_from_slice(&self.sig_dependents[s as usize]);
            }
        }
        out.extend_from_slice(&self.assign_eager);
        out.sort_unstable();
        out.dedup();
    }
}

/// Signals an assign's RHS may read, appended to `out`. Returns false when
/// the tree contains a construct whose dependence is not statically
/// classifiable (see the module docs) — the caller marks the assign eager.
fn assign_input_sigs(e: &Expr, out: &mut Vec<SigId>) -> bool {
    match e {
        // Leaves without signal reads.
        Expr::Lit(_) | Expr::Real(_) => true,
        // The one leaf that reads a signal — whole-signal, memory word, or
        // the flat mirror of a memory (all key on the same SigId, and every
        // memory write path marks that id dirty).
        Expr::Sig(s) => {
            out.push(*s);
            true
        }
        // Pure tree plumbing: dependence is the union of the children's.
        Expr::Bin { l, r, .. } => assign_input_sigs(l, out) & assign_input_sigs(r, out),
        Expr::Un { e, .. } | Expr::ToInt(e) | Expr::Signed(e) => assign_input_sigs(e, out),
        Expr::Cond { c, t, e } => {
            assign_input_sigs(c, out) & assign_input_sigs(t, out) & assign_input_sigs(e, out)
        }
        Expr::Concat(parts) => parts.iter().all(|p| assign_input_sigs(p, out)),
        Expr::Stream { e, .. } | Expr::Resize { e, .. } | Expr::ToString { e, .. } => {
            assign_input_sigs(e, out)
        }
        Expr::Replicate { count, e } => assign_input_sigs(count, out) & assign_input_sigs(e, out),
        Expr::Sel { e, msb, lsb } => {
            assign_input_sigs(e, out) & assign_input_sigs(msb, out) & assign_input_sigs(lsb, out)
        }
        Expr::Idx { e, i } => assign_input_sigs(e, out) & assign_input_sigs(i, out),
        // Edge/prev probes are value-change dependent: the probed signal's
        // change is exactly the trigger, so it belongs in the input set.
        Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) => assign_input_sigs(e, out),
        // Calls may be impure (`$random`, shared-seed functions) or read
        // simulation time (`$now`); attributes include time-dependent
        // members (`'last_event`). Both re-evaluate eagerly.
        Expr::Call { .. } | Expr::SigAttr { .. } => false,
    }
}
