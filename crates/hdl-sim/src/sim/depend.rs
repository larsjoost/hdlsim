//! The continuous-assign worklist index: static dependence extraction from
//! assign RHS trees, the signal→dependent-assigns adjacency, and the
//! wavefront builder that turns a set of changed signals into the assigns
//! to re-evaluate. Procedural continuous assigns (PCA) get the same
//! treatment through a parallel dependence list (`proc_assign_deps`).
//!
//! The fixpoint sweep used to re-evaluate every assign in every pass even
//! though only the assigns reading a changed signal can produce a new
//! value; on large designs that is a 50–200× waste (a 3910-assign design
//! sweeping twice per delta to find 14 changes). The index is derived from
//! `flat` once and rebuilt lazily after checkpoint restore.
//!
//! Extraction is conservative by construction: only constructs whose
//! value-dependence is provable are classified; everything else marks the
//! assign *eager*, and an eager assign re-evaluates in every wavefront
//! exactly as the full sweep did. Calls to *pure* user functions are
//! classifiable — the dependence is the union of the arguments' plus the
//! callee's own global-signal reads (`FuncDep`); impure calls (`$random`,
//! `$now`, system tasks, procedures, functions that write signals) and
//! anything unresolvable stay eager. Transcript-only `report`/`assert`
//! syscalls are value-inert and do not taint: the concurrent statement's
//! equivalent process (LRM 11.6) runs them exactly once per read-signal
//! event, which is the worklist's own wake rule. Signal attributes are
//! value-static
//! (`'length`/`'high`/…): they depend only on their signal, and a memory's
//! `'length` tracks word growth through the same dirty marking. False
//! positives cost re-evals; false negatives would silently drop updates,
//! so nothing unproven is ever indexed.

use super::Simulator;
use hdl_ir::value::{Value, VZ};
use hdl_ir::{Expr, ShapeBind, SigId};

mod funcs;

/// Per-function dependence summary for the assign worklist (see the
/// module docs): `pure` is false when the body may have value-affecting
/// side effects (writes a global signal, calls an impure/unknown callee, or
/// waits) — calls to such a function stay eager. Transcript-only
/// `report`/`assert` syscalls do not taint: they never change the return
/// value, and their firing count is pinned by the same read-signal wake
/// rule the worklist implements (LRM 11.6). `reads` holds the global
/// signal ids (id >= the formal-slot count) the body may read, so a call
/// site depends on them too. Computed in `depend/funcs.rs`.
pub(super) struct FuncDep {
    pub(super) pure: bool,
    pub(super) reads: Vec<SigId>,
}

impl Simulator {
    /// Build the worklist index once. Lazily (re)run at every fixpoint
    /// entry: construction and checkpoint restore both leave it unbuilt,
    /// and `flat` never changes mid-run.
    pub(super) fn ensure_assign_index(&mut self) {
        if self.assign_index_built {
            return;
        }
        self.func_deps = self.compute_func_deps();
        let n_sig = self.flat.signals.len();
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); n_sig];
        let mut eager: Vec<usize> = Vec::new();
        for (ai, a) in self.flat.assigns.iter().enumerate() {
            // Parallel mode: this partition's fixpoint covers only its own
            // assigns; foreign assigns are evaluated by their owner.
            let own = self
                .part
                .as_ref()
                .is_none_or(|p| p.owns_assign.get(ai).copied().unwrap_or(true));
            if !own {
                continue;
            }
            let mut sigs = Vec::new();
            if self.assign_input_sigs(&a.rhs, &mut sigs) {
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
        // Multi-driven signals: group continuous assigns per target signal
        // so the fixpoint can resolve driver values instead of last-write-wins.
        let mut assign_lists: Vec<Vec<usize>> = vec![Vec::new(); n_sig];
        for (ai, a) in self.flat.assigns.iter().enumerate() {
            if let Expr::Sig(s) = a.lhs {
                let s = s as usize;
                if s < n_sig {
                    assign_lists[s].push(ai);
                }
            }
        }
        // A signal whose subtype carries a user resolution function is
        // resolved even with a single continuous assign (a procedural
        // driver may also write it), so it counts as multi-driven.
        self.init_driver_tables(assign_lists, n_sig);
        self.assign_index_built = true;
    }

    /// Per-signal driver bookkeeping for multi-driven (resolved-subtype)
    /// signals: assign-slot lists, initial Z driver values, written flags,
    /// and the procedural-driver slot. A signal whose subtype carries a
    /// user resolution function counts as multi-driven even with one
    /// continuous assign (a process may also drive it).
    fn init_driver_tables(&mut self, assign_lists: Vec<Vec<usize>>, n_sig: usize) {
        self.multi_driven = assign_lists
            .iter()
            .enumerate()
            .map(|(s, l)| l.len() > 1 || self.flat.signals[s].res_fn.is_some())
            .collect();
        self.driver_assigns = assign_lists;
        self.driver_vals = (0..n_sig)
            .map(|s| {
                let w = self.flat.signals[s].width.max(1);
                vec![Value::from_bits(vec![VZ; w]); self.driver_assigns[s].len()]
            })
            .collect();
        self.driver_written = self
            .driver_assigns
            .iter()
            .map(|l| vec![false; l.len()])
            .collect();
        self.proc_driver = vec![None; n_sig];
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

    /// Fill `out` with the procedural continuous assigns to evaluate next:
    /// every PCA on the first settle, then only those whose dependence set
    /// (or eagerness) intersects the changed signals. PCA registrations
    /// live in `proc_assigns`/`proc_assign_deps`.
    pub(super) fn fill_pca_wavefront(&self, dirty: &[SigId], all: bool, out: &mut Vec<usize>) {
        out.clear();
        if all {
            out.extend(0..self.proc_assigns.len());
            return;
        }
        for (i, d) in self.proc_assign_deps.iter().enumerate() {
            let hit = match d {
                None => true,
                Some(deps) => deps.iter().any(|s| dirty.contains(s)),
            };
            if hit {
                out.push(i);
            }
        }
    }

    /// Replace the PCA driving `sig` (LRM 9.2.2): the drive list owns its
    /// copies, and its dependence set is classified here — `None` when the
    /// RHS is not classifiable (impure call, frame-local reads), which
    /// keeps the re-evaluate-every-wavefront behavior.
    pub(super) fn register_pca(&mut self, sig: SigId, lhs: &Expr, rhs: &Expr, locals_len: usize) {
        self.remove_pca(sig);
        self.ensure_assign_index();
        let mut raw = Vec::new();
        lhs.collect_sigs(&mut raw);
        rhs.collect_sigs(&mut raw);
        let mut deps = Vec::new();
        let classifiable = !raw.iter().any(|s| (*s as usize) < locals_len)
            && self.assign_input_sigs(rhs, &mut deps);
        deps.push(sig);
        deps.extend_from_slice(&raw);
        deps.sort_unstable();
        deps.dedup();
        self.proc_assigns.push((sig, lhs.clone(), rhs.clone()));
        self.proc_assign_deps
            .push(if classifiable { Some(deps) } else { None });
    }

    /// Drop every PCA registered on `sig` (`deassign`, or a later PCA on
    /// the same target replacing it).
    pub(super) fn remove_pca(&mut self, sig: SigId) {
        let mut i = 0;
        while i < self.proc_assigns.len() {
            if self.proc_assigns[i].0 == sig {
                self.proc_assigns.remove(i);
                self.proc_assign_deps.remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Signals an assign's RHS may read, appended to `out`. Returns false
    /// when the tree contains a construct whose dependence is not statically
    /// classifiable — the caller marks the assign eager.
    fn assign_input_sigs(&self, e: &Expr, out: &mut Vec<SigId>) -> bool {
        match e {
            // Leaves without signal reads.
            Expr::Lit(_) | Expr::Real(_) => true,
            // Resolved to Sig at elaboration; conservative if one survives.
            Expr::Hier(_) => false,
            // The one leaf that reads a signal — whole-signal, memory word,
            // or the flat mirror of a memory (all key on the same SigId, and
            // every memory write path marks that id dirty).
            Expr::Sig(s) => {
                out.push(*s);
                true
            }
            // Pure tree plumbing: dependence is the union of the children's.
            Expr::Bin { l, r, .. } => {
                self.assign_input_sigs(l, out) & self.assign_input_sigs(r, out)
            }
            Expr::Un { e, .. } | Expr::ToInt(e) | Expr::Signed(e) => self.assign_input_sigs(e, out),
            Expr::Cond { c, t, e } => {
                self.assign_input_sigs(c, out)
                    & self.assign_input_sigs(t, out)
                    & self.assign_input_sigs(e, out)
            }
            Expr::Concat(parts) => parts.iter().all(|p| self.assign_input_sigs(p, out)),
            Expr::Stream { e, .. } | Expr::Resize { e, .. } | Expr::ToString { e, .. } => {
                self.assign_input_sigs(e, out)
            }
            Expr::Replicate { count, e } => {
                self.assign_input_sigs(count, out) & self.assign_input_sigs(e, out)
            }
            Expr::Sel { e, msb, lsb } => {
                self.assign_input_sigs(e, out)
                    & self.assign_input_sigs(msb, out)
                    & self.assign_input_sigs(lsb, out)
            }
            Expr::Idx { e, i } => self.assign_input_sigs(e, out) & self.assign_input_sigs(i, out),
            // Edge/prev probes are value-change dependent: the probed
            // signal's change is exactly the trigger, so it belongs in the
            // input set.
            Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) => self.assign_input_sigs(e, out),
            Expr::Call { name, args, shapes } => self.call_input_sigs(name, args, shapes, out),
            // Attributes are value-static (`'length`/`'high`/…): depend on
            // the signal itself.
            Expr::SigAttr { sig, .. } => {
                out.push(*sig);
                true
            }
        }
    }

    /// A call is classifiable when every same-named user function is pure:
    /// the dependence is the union of the arguments' plus each callee's
    /// global reads. Unknown names (procedures, system tasks) stay eager —
    /// except kernel-internal pure builtins (`$const_idx` and friends, see
    /// [`funcs::kernel_pure_builtin`]), whose dependence is the arguments'
    /// union alone.
    fn call_input_sigs(
        &self,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
        out: &mut Vec<SigId>,
    ) -> bool {
        let Some(cands) = self.funcs.get(&name.to_ascii_lowercase()) else {
            if !funcs::kernel_pure_builtin(name) {
                return false;
            }
            let mut ok = true;
            for a in args {
                ok &= self.assign_input_sigs(a, out);
            }
            for b in shapes {
                ok &= self.assign_input_sigs(&b.lo, out);
                ok &= self.assign_input_sigs(&b.asc, out);
            }
            return ok;
        };
        if cands.iter().any(|&c| !self.func_deps[c].pure) {
            return false;
        }
        let mut ok = true;
        for a in args {
            ok &= self.assign_input_sigs(a, out);
        }
        for b in shapes {
            ok &= self.assign_input_sigs(&b.lo, out);
            ok &= self.assign_input_sigs(&b.asc, out);
        }
        for &c in cands {
            out.extend_from_slice(&self.func_deps[c].reads);
        }
        ok
    }
}

#[cfg(test)]
mod tests;
