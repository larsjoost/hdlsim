//! Signal update and scheduling: the single write path for plain signal
//! values (`set_sig`), the delta-epoch edge test (`'event`/`rising_edge`),
//! and the whole-value view of memory-backed signals. Split out of `sim.rs`
//! to keep every module at its standards baseline.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::Simulator;
use crate::events::SimEvent;
use hdl_ir::elab::FlatSigId;
use hdl_ir::value::Value;

impl Simulator {
    /// True while the signal's most recent change is current: LRM 8.1
    /// `'event` is only true in the simulation cycle the change took effect.
    /// The kernel applies an update in one pump iteration and runs the woken
    /// process in the next — both are the same VHDL delta — so a stamp within
    /// one epoch of now counts; anything older is a previous delta and the
    /// edge test must be false (`prev` alone keeps a clock's pre-edge value
    /// across the whole high phase, which made `wait until rising_edge(clk)
    /// and ready` fire mid-phase, one cycle before the guarded handshake).
    pub(super) fn edge_current(&self, i: usize) -> bool {
        let evt = if i < self.sig_evt.len() {
            self.sig_evt[i]
        } else {
            0
        };
        self.delta_epoch.saturating_sub(evt) <= 1
    }

    /// Returns true if the signal actually changed.
    pub(super) fn set_sig(&mut self, sig: FlatSigId, v: Value) -> bool {
        // No-change is the common case: compare by reference, clone nothing.
        if self.vals[sig as usize] == v {
            return false;
        }
        // One clone each for `vals`/`prev`; the owned pair moves into the
        // change event when one is built (gated below — inline Values clone
        // as plain bytes, the saved work is the event build + dispatch).
        let old = std::mem::replace(&mut self.vals[sig as usize], v.clone());
        self.prev[sig as usize] = old.clone();
        // Worklist seed: the assign fixpoint re-evaluates exactly the
        // assigns reading this signal (see sim/depend.rs).
        self.dirty_sigs.push(sig);
        // Stamp the change's delta epoch — edge tests read it (see field docs).
        self.sig_evt[sig as usize] = self.delta_epoch;
        if !self.watch.is_empty() {
            self.watch_change(sig, &old, &v);
        }
        if !self.when_rules.is_empty() {
            self.when_change(sig, &old, &v);
        }
        // Scheduling only enqueues (the pump runs processes): no emitted line changes.
        self.schedule_sensitive(sig, &old, &v);
        // The change events serve wave/debug/coverage consumers (see
        // `Observer::wants_signal_changes`); a plain run's transcript opts
        // out, so the events are not built at all.
        if self.signal_change_watchers {
            self.emit(SimEvent::SignalChange {
                sig,
                old,
                new: v,
                time_fs: self.time,
            });
            if let Some(p) = self.cur_proc {
                if self.last_driver[sig as usize].map(|(q, _)| q) != Some(p) {
                    self.emit(SimEvent::Driver {
                        sig,
                        proc: p,
                        time_fs: self.time,
                    });
                }
            }
        }
        if let Some(p) = self.cur_proc {
            self.last_driver[sig as usize] = Some((p, self.time));
        }
        true
    }

    /// Whole-value view of a memory-backed signal: words concatenated
    /// MSB-first (element 0 = most significant), the same packing the
    /// elaboration init distribution, aggregate lowering, and `$const_idx`
    /// use. Before the first write the words are the declared depth of X —
    /// the element width alone would shrink every slice/concat built on a
    /// whole-array read (a delayline shift `int_sig <= input & int_sig(0
    /// to …)` then packs its first word with X and never recovers).
    pub(super) fn mem_flat(&self, sig: usize) -> Value {
        let w = self.flat.signals[sig].width.max(1);
        let m = &self.mems[sig];
        if m.is_empty() {
            let depth = self.flat.signals[sig].mem.unwrap_or(0).max(1);
            return Value::x(w.saturating_mul(depth));
        }
        let words: Vec<Value> = m.iter().map(|el| el.clone().resize(w)).collect();
        Value::concat(&words)
    }
}
