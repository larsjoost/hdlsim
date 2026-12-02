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
        // Fresh generation: entries this park pushes are the only live
        // wait entries; entries from earlier parks on the same signals turn
        // stale and get compacted instead of piling up one per re-park.
        self.park_seq += 1;
        let gen = self.park_seq;
        self.arm_gen[i] = gen;
        for e in &self.cur_sens[i] {
            self.sens_index[e.sig as usize].push((pid, gen));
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
        // `cur_sens` already holds the declared list, whose generation-0
        // index entries are the live ones again.
        self.arm_gen[i] = 0;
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
        // — `cur_sens` already holds it (the common case: skip the take).
        if !self.saved_sens[i].is_empty() {
            self.cur_sens[i] = std::mem::take(&mut self.saved_sens[i]);
        }
        // The declared list is live again: its generation-0 entries are.
        self.arm_gen[i] = 0;
    }

    /// A signal changed: wake the processes in its fanout whose edge kind
    /// matches the transition (`old_bit`/`new_bit` are the values' bit 0 —
    /// all the edge test reads) and whose `iff` qualifier (if any) is true
    /// at the edge.
    pub(super) fn schedule_sensitive(&mut self, sig: FlatSigId, old_bit: u8, new_bit: u8) {
        // Lowering-internal signals (`__for_i` loop variables, `__pN_var_*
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
            EdgeKind::Pos => new_bit == V1 && old_bit != V1,
            EdgeKind::Neg => new_bit == V0 && old_bit != V0,
            EdgeKind::Any => true,
        };
        // Fanout-driven wake: only processes whose CURRENT sensitivity (declared
        // list, or the wait they are parked on) includes `sig` are considered —
        // O(fanout) instead of scanning every process per write. Both passes
        // below only read `self` (the edge test uses the passed bits, the `iff` gate
        // evaluates through `&self`), so the fanout list is iterated in place.
        //
        // Each candidate's edge comes from its live list, not the index: the
        // index may hold stale entries from earlier parks (lazy removal —
        // see `park`), which are skipped here and compacted when they
        // dominate. An entry is stale when its generation is not the
        // process's current arm generation (a re-park on the same signal
        // leaves the older entry behind — this is what keeps the list from
        // growing by one per wait) or when the process's live list no
        // longer contains the signal.
        let mut to_wake = std::mem::take(&mut self.wake_scratch);
        to_wake.clear();
        let mut stale = 0usize;
        for &(pid, gen) in &self.sens_index[sig as usize] {
            if gen != 0 && gen != self.arm_gen[pid as usize] {
                stale += 1;
                continue;
            }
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
        // Hoisted out of the loop: a &mut self call below would force a
        // reload of the field per iteration.
        let trace_on = self.trace_on;
        for pid in to_wake.drain(..) {
            if self.parked[pid as usize] && trace_on {
                self.trace(format!(
                    "{}: woken by edge on signal {sig} ({})",
                    self.flat.procs[pid as usize].origin, self.flat.signals[sig as usize].name
                ));
            }
            if self.proc_watch.any {
                let b = |v: u8| match v {
                    V0 => "'0'",
                    V1 => "'1'",
                    _ => "'x'",
                };
                let name = self.flat.signals[sig as usize].name.clone();
                self.note_wake(pid, format!("signal {name} {}->{}", b(old_bit), b(new_bit)));
            }
            self.wake_proc(pid);
        }
        self.wake_scratch = to_wake;
    }

    /// Release a process from its wait and queue it for the active drain in
    /// one pass over the park/active flags — the wake loop runs this per
    /// fanout candidate, so the two flag checks must not be paid twice
    /// (once in `unpark`, once in `activate`).
    fn wake_proc(&mut self, pid: u32) {
        // Parallel mode: foreign processes stay parked in this partition.
        if !self.owns_proc(pid) {
            return;
        }
        let i = pid as usize;
        if self.parked[i] {
            self.parked[i] = false;
            // Same restore as `unpark`: an empty stash means the process
            // parked on its declared list (`park_declared`) — `cur_sens`
            // already holds it. The declared list is live again, so its
            // generation-0 index entries are armed again.
            if !self.saved_sens[i].is_empty() {
                self.cur_sens[i] = std::mem::take(&mut self.saved_sens[i]);
            }
            self.arm_gen[i] = 0;
        }
        if !self.in_active[i] {
            self.in_active[i] = true;
            self.active.push_back(pid);
        }
    }

    /// Drop a signal's stale index entries. Generation-0 (declared)
    /// entries are permanent — the process's declared list comes back on
    /// every `unpark`/`park_declared`, so they must survive while the
    /// process is parked on a wait. Wait entries are kept only while their
    /// generation is the process's current arm generation.
    fn compact_sens_index(&mut self, sig: FlatSigId) {
        let idx = &mut self.sens_index[sig as usize];
        idx.retain(|&(pid, gen)| gen == 0 || gen == self.arm_gen[pid as usize]);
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
                let saved_stable = self.stable_trees.replace(false);
                let r = truthy(&self.eval_expr(c, None));
                self.expr_memo.set(saved);
                self.stable_trees.set(saved_stable);
                r
            }
        }
    }
}
