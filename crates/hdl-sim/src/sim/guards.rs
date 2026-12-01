//! The internal error guards that latch while evaluating and report at the
//! pump level: function-recursion depth, the per-activation function-call
//! runaway budget, and the graceful memory guard. Each latches (or stops)
//! from deep inside `&self` evaluation, and its report is emitted later
//! from `&mut self` context.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::Simulator;
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::fmt_time;

impl Simulator {
    /// Report a latched function-recursion stop (latched by
    /// `run_func`/`run_procedure`, which only unwind with X): emits the
    /// diagnostic and flags the run as error-stopped. Returns true when a
    /// latch was pending. Checked at the top of the pump loop *and* before
    /// the no-events exit — the latch is set while the last processes run,
    /// and the loop can otherwise end without reporting it.
    pub(super) fn report_fn_recursion(&mut self) -> bool {
        if let Some(name) = self.fn_recursion.take() {
            let root = self
                .cur_root_fn
                .get()
                .map(|i| self.flat.functions[i].name.clone())
                .unwrap_or_else(|| "?".to_string());
            // Tail of the chain captured at latch time; a repeating suffix
            // is the overload-dispatch cycle.
            let tail: Vec<String> = self
                .fn_chain
                .borrow()
                .iter()
                .rev()
                .take(14)
                .rev()
                .cloned()
                .collect();
            self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!(
                    "error: function call depth exceeded ({} nested calls) at t={} — probable infinite recursion in function '{name}' (call tree rooted at '{root}', chain tail: {}); simulation stopped\n",
                    self.max_func_depth,
                    fmt_time(self.time),
                    tail.join(" > ")
                ),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Error),
                });
            self.stopped = true;
            self.error_stopped = true;
            return true;
        }
        false
    }

    /// Report a latched slot-splice guard drop (latched by `slot_splice`,
    /// which only drops the write): emits the diagnostic as a warning and
    /// lets the run continue — the drop corrupts the written slot, and the
    /// design's own checks surface that, but the run stays bounded.
    /// Checked at the top of the pump loop and before the no-events exit,
    /// like [`Self::report_fn_recursion`]. Returns true when a latch was
    /// pending.
    pub(super) fn report_slot_spill(&mut self) -> bool {
        if let Some(where_) = self.slot_spill.take() {
            self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!(
                    "warning: local-slot write dropped at t={} — {} lies outside the 1M-bit slot guard, usually a wrong 'length on an unconstrained formal\n",
                    fmt_time(self.time),
                    where_
                ),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Warning),
            });
            return true;
        }
        false
    }

    /// Snapshot the active call chain (names, innermost last) for the
    /// latch reports — this reveals the recursion cycle or the misfit
    /// dispatch. Called when either latch fires.
    pub(super) fn capture_fn_chain(&self) {
        let stack = self.fn_stack.borrow().clone();
        *self.fn_chain.borrow_mut() = stack
            .into_iter()
            .map(|i| self.flat.functions[i].name.clone())
            .collect();
    }

    /// Report the function-call runaway latch (see `fn_calls`). Same shape
    /// as [`Self::report_fn_recursion`], but for bounded-depth loops whose
    /// body only calls functions.
    pub(super) fn report_fn_runaway(&mut self) -> bool {
        if let Some((origin, name)) = self.fn_runaway.take() {
            let root = self
                .cur_root_fn
                .get()
                .map(|i| self.flat.functions[i].name.clone())
                .unwrap_or_else(|| "?".to_string());
            let chain = self.fn_chain.borrow().clone();
            // Show the tail of the chain; a repeating suffix is the cycle.
            let tail: Vec<String> = chain.iter().rev().take(14).rev().cloned().collect();
            self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!(
                    "error: function call limit exceeded ({} calls in one process activation) at t={} — process '{origin}' loops while calling function '{name}' (call tree rooted at '{root}', chain tail: {}); simulation stopped\n",
                    self.max_fn_calls,
                    fmt_time(self.time),
                    tail.join(" > ")
                ),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Error),
                });
            self.stopped = true;
            self.error_stopped = true;
            return true;
        }
        false
    }

    /// Graceful memory guard (`--max-mem-mb`): over the limit, stop
    /// with an actionable diagnostic instead of being OOM-killed (exit 137,
    /// no output). Throttled to every 128th call — the `/proc` read is not
    /// free in the hot loop. Returns false when the run must stop.
    pub(super) fn check_mem(&mut self) -> bool {
        let Some(limit_kb) = self.max_mem_kb else {
            return true;
        };
        let n = self.mem_checks.get() + 1;
        self.mem_checks.set(n);
        if n > 1 && n % 128 != 0 {
            return true;
        }
        let Some(peak_kb) = crate::meminfo::peak_rss_kb() else {
            return true;
        };
        if peak_kb <= limit_kb {
            return true;
        }
        self.emit(SimEvent::Message {
            scope: self.cur_scope(),
            text: crate::meminfo::limit_message("simulate", peak_kb, limit_kb),
            time_fs: self.time,
            span: self.cur_span,
            severity: Some(MessageSeverity::Error),
        });
        self.stopped = true;
        self.error_stopped = true;
        false
    }
}
