//! Memory-word and memory-slice writes: the element-level write path for
//! memory-backed signals, the whole-array distribute (element 0 takes the
//! most significant part), the memory-grow RSS guard, and the watch report
//! for element writes.
//!
//! Split out of `assign.rs` (the assign-target machinery) as its own child
//! module of `sim` — both read the kernel's private fields, the same
//! pattern as `sim/probe.rs`.

use super::Simulator;
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::elab::FlatSigId;
use hdl_ir::value::{Value, VX};
use hdl_ir::SigId;

impl Simulator {
    /// Element-order conversion between a subprogram frame's flat image and
    /// a memory-backed signal's canonical whole value. The frame's image is
    /// LSB-end (element k at bits [k*ew, (k+1)*ew) — how the frame's
    /// element splice/read address it); the signal's whole value is MSB-end
    /// (element k at bits [total-(k+1)*ew, total-k*ew) — `mem_flat`'s word
    /// order, and the order `mem_distribute` expects). The permutation is
    /// an involution, so one function serves copy-in and copy-back; each
    /// element's internal bit order is preserved.
    pub(super) fn mem_elem_reverse(v: &Value, ew: usize) -> Value {
        let total = v.width();
        if ew == 0 || total == 0 || total % ew != 0 {
            return v.clone();
        }
        let n = total / ew;
        if n <= 1 {
            return v.clone();
        }
        let mut bits = vec![VX; total];
        for i in 0..n {
            for j in 0..ew {
                // Element reorder only: out element i = in element (n-1-i),
                // bits within each element keep their order.
                bits[i * ew + j] = v.bit(total - (i + 1) * ew + j);
            }
        }
        Value::from_bits(bits)
    }

    /// Whole-array assign onto a memory-backed signal: distribute the flat
    /// value across the words (element 0 takes the most significant part),
    /// then mirror the flat value into `vals` so watch/wave output and
    /// scalar sensitivity see the same value a whole-signal read returns.
    pub(super) fn mem_distribute(&mut self, sig: usize, v: Value) -> bool {
        let w = self.flat.signals[sig].width.max(1);
        // First write materializes the words at the declared depth — an
        // empty `mems` here would drop the write and the array would stay
        // empty (every later element read X) forever.
        if self.mems[sig].is_empty() {
            let depth = self.flat.signals[sig].mem.unwrap_or(0);
            if depth == 0 {
                return false;
            }
            self.mems[sig].resize(depth, Value::x(w));
        }
        let n = self.mems[sig].len();
        let total = w * n;
        let flat = super::fit_width(v, total);
        for i in 0..n {
            let el = flat.slice(total - 1 - i * w, total - (i + 1) * w);
            if self.mems[sig][i] != el {
                let old = self.mems[sig][i].clone();
                self.mems[sig][i] = el;
                self.wake_mem_watchers(sig, i, old);
            }
        }
        self.set_sig(sig as FlatSigId, flat)
    }

    /// Cap for growing a memory on an indexed write (`--max-signal-mb`,
    /// shared with `alloc_report`'s per-signal estimate): a write at an index
    /// in the 2³² range is an underflowed/negative address from an
    /// unelaborated generic, and `resize` would abort the process (96 GiB
    /// class) before any RSS guard could run. Over the cap: report the
    /// signal, the index, and the declared depth, and stop the run.
    pub(super) fn mem_grow_ok(&mut self, sig: usize, a: usize) -> bool {
        let cap_bytes = crate::meminfo::signal_limit_bytes();
        // Same estimate as `alloc_report`: a stored word costs its Value
        // header (~24 bytes) plus 1 byte per bit — a 1-bit memory at 2³²
        // words is ~96 GiB of headers alone, so the cap must be on bytes,
        // not word count.
        let bytes = (24 + self.flat.signals[sig].width.max(1) as u64).saturating_mul(a as u64 + 1);
        if bytes <= cap_bytes {
            return true;
        }
        // Report the first violation only: a runaway loop writes thousands of
        // out-of-range indexes within one delta, and each report is a full
        // sentence.
        if !self.error_stopped {
            self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!(
                    "error: memory write to '{}' at index {} would grow it past \
                     --max-signal-mb (declared depth {} words) — the index is \
                     probably an underflowed or negative address (an unelaborated \
                     generic or range); raise --max-signal-mb only if the \
                     design is genuinely this big",
                    self.flat.signals[sig].name,
                    a,
                    self.flat.signals[sig].mem.unwrap_or(0)
                ),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Error),
            });
        }
        self.stopped = true;
        self.error_stopped = true;
        false
    }

    /// Report a mem element write on the watch list: the whole-array
    /// before/after images around `watch_change_elem`. `old_flat` is the
    /// pre-write image captured by the caller (None = not watched, no
    /// change, or not the element owner); the post-write image is built
    /// here, after the element landed.
    pub(super) fn watch_mem_elem_write(
        &mut self,
        sig: usize,
        a: u64,
        new_elem_meta: bool,
        old_flat: Option<Value>,
    ) {
        if let Some(old_flat) = old_flat {
            let new_flat = self.mem_flat(sig);
            self.watch_change_elem(
                sig as FlatSigId,
                a as usize,
                new_elem_meta,
                &old_flat,
                &new_flat,
            );
        }
    }

    /// One memory word write. Must report a real change so the
    /// continuous-assign fixpoint re-sweeps: assigns are evaluated in
    /// order, and without a reported change a whole-memory compare
    /// scheduled before this write (`arr = (OTHERS => '1')`) would never
    /// re-run — the fixpoint stops on the first change-free sweep.
    pub(super) fn assign_mem_word(&mut self, sig: usize, a: u64, v: Value) -> bool {
        let w = self.flat.signals[sig].width.max(1);
        let mut changed = false;
        if (a as usize) < self.mems[sig].len() {
            let old = self.mems[sig][a as usize].clone();
            let new = v.resize(w);
            changed = old != new;
            // The watch line shows the whole array, so the pre-write image
            // must be captured before the element lands (only when the
            // watch covers this signal — `mem_flat` builds the image).
            let new_elem_meta = new.has_meta();
            let old_flat =
                (changed && self.watch_elem_report(sig as FlatSigId)).then(|| self.mem_flat(sig));
            self.mems[sig][a as usize] = new;
            // Word writes bypass `set_sig` (the flat mirror is stale until a
            // whole-array write): mark the memory dirty so assigns reading
            // elements re-evaluate (see sim/depend.rs).
            self.dirty_sigs.push(sig as SigId);
            self.watch_mem_elem_write(sig, a, new_elem_meta, old_flat);
            self.wake_mem_watchers(sig, a as usize, old);
            // Parallel mode: an owned boundary memory publishes its whole
            // image so a foreign element read sees this write next round.
            if changed {
                self.publish_boundary(sig as SigId);
            }
        } else if self.mem_grow_ok(sig, a as usize) {
            let old = Value::x(w);
            let old_flat = self
                .watch_elem_report(sig as FlatSigId)
                .then(|| self.mem_flat(sig));
            self.mems[sig].resize(a as usize + 1, Value::x(w));
            let new = v.resize(w);
            changed = old != new;
            let new_elem_meta = new.has_meta();
            self.mems[sig][a as usize] = new;
            self.dirty_sigs.push(sig as SigId);
            self.watch_mem_elem_write(sig, a, new_elem_meta, old_flat);
            self.wake_mem_watchers(sig, a as usize, old);
            if changed {
                self.publish_boundary(sig as SigId);
            }
        }
        changed
    }

    /// `arr(i)(msb downto lsb) <= v` — slice write into one memory word.
    pub(super) fn assign_mem_slice(
        &mut self,
        sig: usize,
        a: u64,
        msb: usize,
        lsb: usize,
        v: Value,
    ) -> bool {
        let w = self.flat.signals[sig].width.max(1);
        if (a as usize) >= self.mems[sig].len() && !self.mem_grow_ok(sig, a as usize) {
            return false;
        }
        if (a as usize) >= self.mems[sig].len() {
            self.mems[sig].resize(a as usize + 1, Value::x(w));
        }
        let old = self.mems[sig][a as usize].clone();
        let mut cur = old.clone();
        // A well-formed slice entirely beyond the word's
        // width has no storage to write: drop it instead
        // of clamping onto the top bit (same rule as the
        // signal arm below — two clamped half-writes with
        // different sources would fight every fixpoint
        // sweep and trip the combinational-loop guard).
        if msb >= lsb && lsb >= cur.width() {
            return false;
        }
        // Same clamp as the signal arm: dynamic slice
        // bounds must not wrap the bit loop.
        let msb = msb.min(cur.width().saturating_sub(1));
        let lsb = lsb.min(msb);
        let v = v.resize(msb - lsb + 1);
        for j in 0..=(msb - lsb) {
            cur.set_bit(lsb + j, v.bit(j));
        }
        // Report the change for the same fixpoint reason
        // as the whole-word write above.
        let changed = old != cur;
        let new_elem_meta = cur.has_meta();
        let old_flat =
            (changed && self.watch_elem_report(sig as FlatSigId)).then(|| self.mem_flat(sig));
        self.mems[sig][a as usize] = cur.clone();
        self.watch_mem_elem_write(sig, a, new_elem_meta, old_flat);
        // Word writes bypass `set_sig` — mark the memory dirty for the
        // assign worklist (see sim/depend.rs).
        self.dirty_sigs.push(sig as SigId);
        self.wake_mem_watchers(sig, a as usize, old);
        // Parallel mode: an owned boundary memory publishes its whole
        // image, matching `assign_mem_word` — without it a foreign
        // element read never sees this slice write (the last image
        // published at the exchange would predate it).
        if changed {
            self.publish_boundary(sig as SigId);
        }
        changed
    }
}
