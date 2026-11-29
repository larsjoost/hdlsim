//! The sensitivity index and its lifecycle: `park`/`unpark` swap a parked
//! process's wake edges in and out of the signal → (proc, edge) index, and
//! `schedule_sensitive` wakes the fanout of a changed signal (evaluating SV
//! `iff` qualifiers at the edge). Child module of `sim` so it can read the
//! kernel's private fields, the same pattern as `sim/ckpt.rs`.

use super::{truthy, Simulator};
use hdl_ir::elab::FlatSigId;
use hdl_ir::ir::{Edge, EdgeKind, Expr};
use hdl_ir::value::{V0, V1};

impl Simulator {
    /// Park a process on an event list, at most once per process. The
    /// process's live wake list (`cur_sens`) swaps from its declared
    /// sensitivity to the wait's edges — while parked, only those can wake
    /// it.
    ///
    /// The index update is lazy: the wait's signals get a pid pushed, and
    /// the process's other (declared) entries stay armed. Stale entries
    /// cannot wake anything — the wake test resolves the process's live
    /// list first — and `schedule_sensitive` compacts them when they
    /// dominate a signal's list. This keeps park O(own edges) instead of
    /// scanning (and reallocating) the shared per-signal lists, which on
    /// clocked designs hold every parked process.
    pub(super) fn park(&mut self, pid: u32, edges: Vec<Edge>) {
        let i = pid as usize;
        if self.parked[i] {
            if self.trace_on {
                self.trace(format!(
                    "{}: park SKIPPED, already parked",
                    self.flat.procs[pid as usize].origin
                ));
            }
            return;
        }
        if self.trace_on {
            self.trace(format!(
                "{}: park on {:?}",
                self.flat.procs[pid as usize].origin, edges
            ));
        }
        self.saved_sens[i] = std::mem::take(&mut self.cur_sens[i]);
        self.cur_sens[i] = edges;
        for e in &self.cur_sens[i] {
            self.sens_index[e.sig as usize].push(pid);
        }
        self.parked[i] = true;
    }

    /// Re-park an `always` process on its declared sensitivity after its
    /// body ran. `cur_sens` already holds that list and its index entries
    /// stayed armed while the body ran (lazy removal), so parking is just
    /// the flag — no clone, no index churn per activation.
    pub(super) fn park_declared(&mut self, pid: u32) {
        let i = pid as usize;
        if self.parked[i] {
            return;
        }
        self.parked[i] = true;
    }

    /// Release a process from its wait, restoring its declared sensitivity.
    /// Called before re-activation.
    pub(super) fn unpark(&mut self, pid: u32) {
        let i = pid as usize;
        if !self.parked[i] {
            return;
        }
        self.parked[i] = false;
        // Swap the declared list back out of the stash. An empty stash
        // means the process parked on its declared list (`park_declared`)
        // — `cur_sens` already holds it.
        let declared = std::mem::take(&mut self.saved_sens[i]);
        if !declared.is_empty() {
            self.cur_sens[i] = declared;
        }
    }

    /// A signal changed: wake the processes in its fanout whose edge kind
    /// matches the transition and whose `iff` qualifier (if any) is true at
    /// the edge.
    pub(super) fn schedule_sensitive(
        &mut self,
        sig: FlatSigId,
        old: &super::Value,
        new: &super::Value,
    ) {
        // Lowering-internal signals (`__for_i` loop variables, `__pN_var_*`
        // variable mirrors) are not VHDL signals: writing them must never
        // wake a process. A (ALL) process's collect_sigs sensitivity
        // includes them — the loop reads its own variable, the body reads
        // its variables — so an unfiltered wake lets a process wake on its
        // own loop/variable writes: an infinite zero-delay loop (observed
        // as a (ALL) tb stimulus process re-running on every `__for_i`
        // iteration write). Precomputed at build (see `sig_internal`).
        if self.sig_internal[sig as usize] {
            return;
        }
        let edge_of = |ek: &EdgeKind| match ek {
            EdgeKind::Pos => new.bit(0) == V1 && old.bit(0) != V1,
            EdgeKind::Neg => new.bit(0) == V0 && old.bit(0) != V0,
            EdgeKind::Any => true,
        };
        // Fanout-driven wake: only processes whose CURRENT sensitivity (declared
        // list, or the wait they are parked on) includes `sig` are considered —
        // O(fanout) instead of scanning every process per write. Both passes
        // below only read `self` (the edge test uses old/new, the `iff` gate
        // evaluates through `&self`), so the fanout list is iterated in place.
        //
        // Each candidate's edge comes from its live list, not the index: the
        // index may hold stale duplicates from earlier parks (lazy removal —
        // see `park`), which are skipped here and compacted when they dominate.
        let mut to_wake = std::mem::take(&mut self.wake_scratch);
        to_wake.clear();
        let mut stale = 0usize;
        for &pid in &self.sens_index[sig as usize] {
            let Some(e) = self.cur_sens[pid as usize].iter().find(|e| e.sig == sig) else {
                stale += 1;
                continue;
            };
            if edge_of(&e.kind) && self.edge_iff_true(&e.iff) {
                to_wake.push(pid);
            }
        }
        let fanout = self.sens_index[sig as usize].len();
        if stale >= 8 && stale * 2 >= fanout {
            self.compact_sens_index(sig);
        }
        for pid in to_wake.drain(..) {
            if self.parked[pid as usize] && self.trace_on {
                self.trace(format!(
                    "{}: woken by edge on signal {sig} ({})",
                    self.flat.procs[pid as usize].origin, self.flat.signals[sig as usize].name
                ));
            }
            self.unpark(pid);
            self.activate(pid);
        }
        self.wake_scratch = to_wake;
    }

    /// Drop a signal's stale index entries (processes that no longer list
    /// the signal in their live wake list). Piggybacks on the wake scan,
    /// which already classified every entry.
    fn compact_sens_index(&mut self, sig: FlatSigId) {
        let idx = &mut self.sens_index[sig as usize];
        idx.retain(|&pid| self.cur_sens[pid as usize].iter().any(|e| e.sig == sig));
    }

    /// The `iff` gate of a wake edge (SV LRM 9.4.2.3): the edge fires only
    /// when the qualifier condition is true at the edge. `None` (plain edge,
    /// or any VHDL edge) is unconditional; an x/z condition reads false.
    fn edge_iff_true(&self, iff: &Option<Expr>) -> bool {
        match iff {
            None => true,
            Some(c) => {
                // `schedule_sensitive` runs inside the fixpoint's memo region
                // (assign drives reach it through `set_sig`), but the Edge
                // trees here are per-wake/park clones — `schedule_sensitive`
                // clones the fanout list, `park`/`unpark` swap wait edges in
                // and out — so their addresses churn and get recycled, and a
                // pointer-keyed flags memo could return a stale
                // classification. Walk uncached, like the PCA trees (see
                // `sim/type_flags.rs`).
                let saved = self.expr_memo.replace(false);
                let r = truthy(&self.eval_expr(c, None));
                self.expr_memo.set(saved);
                r
            }
        }
    }
}
