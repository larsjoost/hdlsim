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
use hdl_ir::value::{Value, V0, V1, VX};
use hdl_ir::Expr;

impl Simulator {
    /// The signal's module language: the `is_vhdl` flag from the flat
    /// signature, read by every assign-path width fit (VHDL targets of a
    /// mismatched-length assign keep the source's high bits, Verilog the low).
    pub(super) fn sig_is_vhdl(&self, s: usize) -> bool {
        self.flat.signals[s].is_vhdl
    }

    /// Width-fit an assigned value for signal `s` under its module's
    /// language (see `fit_width` and `sig_is_vhdl`).
    pub(super) fn sig_fit_width(&self, v: Value, w: usize, s: usize) -> Value {
        super::fit_width(v, w, self.sig_is_vhdl(s))
    }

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

    /// Returns true if the signal actually changed. Writes to a `force`d
    /// signal are dropped — the forced value holds until `release`
    /// (IEEE 1364 §11.5); the force itself writes through `set_sig_force`.
    pub(super) fn set_sig(&mut self, sig: FlatSigId, v: Value) -> bool {
        if self.forced.get(sig as usize).is_some_and(|f| f.is_some()) {
            return false;
        }
        self.set_sig_force(sig, v)
    }

    /// The write path bypassing the force check — used by the `force`
    /// statement itself to install the forced value.
    pub(super) fn set_sig_force(&mut self, sig: FlatSigId, v: Value) -> bool {
        // No-change is the common case: compare by reference, clone nothing.
        if self.vals[sig as usize] == v {
            return false;
        }
        // The new value moves into `vals` (no clone); `prev` keeps one clone
        // of the old. Scheduling reads only the two bit-0 states (edge
        // tests), so it takes them as plain bytes — the full values are
        // only cloned for the watch/event paths, which are gated below.
        let old_bit = self.vals[sig as usize].bit(0);
        let new_bit = v.bit(0);
        let old = std::mem::replace(&mut self.vals[sig as usize], v);
        self.prev[sig as usize] = old.clone();
        // Record the new value in the history ring for 'delayed(T) — only
        // for signals the design actually reads with 'delayed (the inner
        // Vec is non-empty only for those; see `build.rs::init_sig_history`).
        if (sig as usize) < self.sig_history.len() && !self.sig_history[sig as usize].is_empty() {
            let h = &mut self.sig_history[sig as usize];
            h.push((self.time, self.vals[sig as usize].clone()));
            if h.len() > 1024 {
                h.remove(0);
            }
        }
        // Worklist seed: the assign fixpoint re-evaluates exactly the
        // assigns reading this signal (see sim/depend.rs).
        self.dirty_sigs.push(sig);
        // Stamp the change's delta epoch — edge tests read it (see field docs).
        self.sig_evt[sig as usize] = self.delta_epoch;
        if !self.watch.is_empty() || !self.when_rules.is_empty() || self.proc_watch.any {
            let new = self.vals[sig as usize].clone();
            if !self.watch.is_empty() || self.proc_watch.any {
                self.watch_change(sig, &old, &new);
            }
            if !self.when_rules.is_empty() {
                self.when_change(sig, &old, &new);
            }
        }
        // Scheduling only enqueues (the pump runs processes): no emitted line changes.
        self.schedule_sensitive(sig, old_bit, new_bit);
        // The change events serve wave/debug/coverage consumers (see
        // `Observer::wants_signal_changes`); a plain run's transcript opts
        // out, so the events are not built at all.
        if self.signal_change_watchers {
            self.emit(SimEvent::SignalChange {
                sig,
                old,
                new: self.vals[sig as usize].clone(),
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
        // Parallel mode: an owned boundary signal's new value is published
        // to the reading partitions at the next lockstep exchange.
        self.publish_boundary(sig);
        true
    }

    /// Publish a signal's current value to the reading partitions at the
    /// next lockstep exchange. A memory-backed signal publishes its whole
    /// concatenated image (`mem_flat`): element writes bypass `vals`, so
    /// the words are the value's home and the mirror may be stale.
    pub(super) fn publish_boundary(&mut self, sig: FlatSigId) {
        let Some(p) = self.part.as_ref() else {
            return;
        };
        let nba = self.in_nba.get();
        let epoch = self.delta_epoch;
        if p.owns_boundary.get(sig as usize).copied().unwrap_or(false) {
            let v = if self.is_mem[sig as usize] {
                self.mem_flat(sig as usize)
            } else {
                self.vals[sig as usize].clone()
            };
            self.boundary_out.push((sig, None, v, nba, epoch));
            return;
        }
        // Split signal: publish only the element ranges this partition
        // owns; foreign elements are not this partition's to report. A
        // mem-backed split signal's element writes live in the words, so
        // publish from the whole-image view (`mem_flat`), not the stale
        // `vals`.
        if let Some(ranges) = p.split_by_sig.get(&{ sig }) {
            let img = if self.is_mem[sig as usize] {
                self.mem_flat(sig as usize)
            } else {
                self.vals[sig as usize].clone()
            };
            for &(msb, lsb) in ranges {
                let v = img.slice(msb as usize, lsb as usize);
                self.boundary_out
                    .push((sig, Some((msb, lsb)), v, nba, epoch));
            }
        }
    }

    /// Apply a boundary value received from another partition at a lockstep
    /// exchange: update local state and wake local waiters, but emit no
    /// events and do not re-publish — the owning partition already reported
    /// the change (and owns the watch hooks for it).
    pub(super) fn apply_boundary(&mut self, sig: FlatSigId, range: Option<(u32, u32)>, v: Value) {
        let i = sig as usize;
        // The splice base must be this partition's current truth: element
        // writes to a mem-backed signal live in the words (`vals` is stale
        // there — including a partition's own just-written elements), so
        // rebuild the image before splicing a received range into it.
        // Plain signals keep `vals` (always fresh) and the value-equal
        // early-out.
        let (new, force) = match range {
            None => (v, false),
            Some((msb, lsb)) => {
                let base = if self.is_mem[i] {
                    self.mem_flat(i)
                } else {
                    self.vals[i].clone()
                };
                (
                    base.with_slice(msb as usize, lsb as usize, &v),
                    self.is_mem[i],
                )
            }
        };
        if !force && self.vals[i] == new {
            return;
        }
        let old_bit = self.vals[i].bit(0);
        let new_bit = new.bit(0);
        self.prev[i] = std::mem::replace(&mut self.vals[i], new);
        if self.is_mem[i] {
            self.apply_mem_image(i);
        }
        self.dirty_sigs.push(sig);
        self.sig_evt[i] = self.delta_epoch;
        self.schedule_sensitive(sig, old_bit, new_bit);
    }

    /// Distribute an exchanged whole-memory image into this partition's
    /// words (element reads and writes live in `mems`, not `vals`):
    /// materialize the declared depth on first arrival, then split the flat
    /// image element-0-MSB exactly like `mem_distribute`. No events and no
    /// re-publish — the owning partition owns the change reports.
    fn apply_mem_image(&mut self, i: usize) {
        let w = self.flat.signals[i].width.max(1);
        if self.mems[i].is_empty() {
            let depth = self.flat.signals[i].mem.unwrap_or(0);
            if depth == 0 {
                return;
            }
            self.mems[i].resize(depth, Value::x(w));
        }
        let n = self.mems[i].len();
        let total = w * n;
        let flat = self.sig_fit_width(self.vals[i].clone(), total, i);
        for k in 0..n {
            let el = flat.slice(total - 1 - k * w, total - (k + 1) * w);
            let old = std::mem::replace(&mut self.mems[i][k], el);
            self.wake_mem_watchers(i, k, old);
        }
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
        Value::concat_resized(m, w)
    }

    /// `rising_edge(sig)` / `falling_edge(sig)` (and the lowered `posedge`/
    /// `negedge` probes): true only in the delta the change took effect —
    /// see `edge_current` for the epoch rule.
    pub(super) fn eval_edge(&self, e: &Expr, locals: Option<&Vec<Value>>, rising: bool) -> Value {
        let v = self.eval_tree(e, locals);
        let i = match e {
            Expr::Sig(s) => *s as usize,
            _ => return Value::x(1),
        };
        let cur = v.bit(0);
        let prev = if i < self.prev.len() {
            self.prev[i].bit(0)
        } else {
            VX
        };
        let hit = if rising {
            cur == V1 && prev == V0
        } else {
            cur == V0 && prev == V1
        };
        Value::from_u64(1, (self.edge_current(i) && hit) as u64)
    }

    /// `sig'last_value` (`Expr::Prev`): the value before the current delta.
    pub(super) fn eval_prev(&self, e: &Expr, locals: Option<&Vec<Value>>) -> Value {
        let v = self.eval_tree(e, locals);
        match e {
            Expr::Sig(s) => {
                let i = *s as usize;
                if i < self.prev.len() {
                    self.prev[i].clone()
                } else {
                    v
                }
            }
            _ => v,
        }
    }
}
