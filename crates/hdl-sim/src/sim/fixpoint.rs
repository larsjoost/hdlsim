//! The continuous-assign fixpoint: sweep all continuous assigns (and the
//! procedural continuous assignments) until they settle, with the
//! runaway/interrupt checks that keep a non-converging design from
//! grinding. This is the only place that owns the `expr_memo` arming
//! contract for assign trees — see the notes inline and
//! `sim/type_flags.rs`.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::Simulator;
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::fmt_time;

/// Why the assign sweep stopped early: the runaway-call latch (whose
/// report clears the sentinel proc id) or an external interrupt (whose
/// dump keeps naming the sweep).
enum FixStop {
    Runaway,
    Interrupt,
}

impl Simulator {
    /// Evaluate all continuous assigns until stable. Returns true if any signal
    /// changed (which may have scheduled processes).
    pub(super) fn eval_assigns_fixpoint(&mut self) -> bool {
        let mut any = false;
        self.cur_proc = Some(u32::MAX);
        // The sweep is not a source statement: messages emitted here must not
        // inherit the last process statement's span.
        self.cur_span = None;
        self.fn_calls.set(0); // per-fixpoint call budget (see run_func)
                              // Assign expressions are `flat`-owned — evaluated by reference on
                              // every sweep, so their type flags memoize across delta cycles.
        let saved_memo = self.expr_memo.replace(true);
        for sweep in 0..10_000 {
            self.delta_guard += 1;
            self.fix_sweep = sweep as u64 + 1;
            self.maybe_heartbeat();
            let mut changed = false;
            let mut n_changed = 0u64;
            let n_assigns = self.flat.assigns.len();
            for ai in 0..n_assigns {
                if self.fix_eval_assign(ai, &mut n_changed) {
                    changed = true;
                }
                // A non-converging fixpoint whose assigns call heavy
                // functions would grind through all 10_000 sweeps before
                // the pump can report the latched runaway-call budget —
                // surface it mid-sweep (a check per assign is cheap).
                if ai % 64 == 0 {
                    match self.fix_sweep_guard(n_changed) {
                        // Runaway: clear the sentinel proc so the report is
                        // not attributed to the sweep.
                        Some(FixStop::Runaway) => {
                            self.cur_proc = None;
                            self.expr_memo.set(saved_memo);
                            return any;
                        }
                        // Same for an external interrupt: report it at the pump
                        // level (with the location) instead of grinding on. Keep
                        // the sentinel cur_proc so the dump names the sweep.
                        Some(FixStop::Interrupt) => {
                            self.expr_memo.set(saved_memo);
                            return any;
                        }
                        None => self.maybe_heartbeat(),
                    }
                }
            }
            // Procedural continuous assignments drive in the same fixpoint as
            // continuous assigns (their RHS may read either kind of source).
            // Their trees are runtime-registered clones — removed by
            // `deassign`, re-cloned on re-`assign` — not flat-stable, so
            // they walk uncached (see sim/type_flags.rs).
            let pca_memo = self.expr_memo.replace(false);
            if self.eval_proc_assigns(&mut n_changed) {
                changed = true;
            }
            self.expr_memo.set(pca_memo);
            self.fix_changed = n_changed;
            any |= changed;
            if !changed {
                self.cur_proc = None;
                self.expr_memo.set(saved_memo);
                return any;
            }
        }
        self.expr_memo.set(saved_memo);
        self.fail_comb_loop();
        any
    }

    /// Evaluate one continuous assign and write its target. Returns true
    /// when the write changed a signal.
    fn fix_eval_assign(&mut self, ai: usize, n_changed: &mut u64) -> bool {
        let a = &self.flat.assigns[ai];
        let rhs = self.eval_assign_rhs(&a.lhs, &a.rhs, None);
        let rhs = self.convert_for_target(&a.lhs, &a.rhs, rhs, None);
        if !self.trace_assigns.is_empty() {
            self.assign_trace_eval(ai, &a.lhs, &a.rhs, &rhs);
        }
        let lhs = a.lhs.clone();
        if self.assign_to(&lhs, rhs, None) {
            *n_changed += 1;
            true
        } else {
            false
        }
    }

    /// Mid-sweep budget/interrupt guard (checked every 64 assigns): the
    /// latched runaway-call budget or an external interrupt. `None` = keep
    /// sweeping.
    fn fix_sweep_guard(&mut self, n_changed: u64) -> Option<FixStop> {
        self.fix_changed = n_changed;
        if self.report_fn_runaway() {
            return Some(FixStop::Runaway);
        }
        if self.stop_requested() {
            return Some(FixStop::Interrupt);
        }
        None
    }

    /// One sweep of the active procedural continuous assignments (LRM 9.2.2).
    /// Appends the number of changed writes to `n_changed`; returns true when
    /// any signal changed (which may have scheduled processes).
    fn eval_proc_assigns(&mut self, n_changed: &mut u64) -> bool {
        let mut changed = false;
        for pi in 0..self.proc_assigns.len() {
            let (_, lhs, rhs) = self.proc_assigns[pi].clone();
            let v = self.eval_assign_rhs(&lhs, &rhs, None);
            let v = self.convert_for_target(&lhs, &rhs, v, None);
            if self.assign_to(&lhs, v, None) {
                changed = true;
                *n_changed += 1;
            }
        }
        changed
    }

    /// Report unconverged continuous assigns: the combinational-loop guard.
    /// An unbounded failure would otherwise spin the delta loop forever
    /// without time ever advancing (so --max-time could not stop it).
    fn fail_comb_loop(&mut self) {
        self.cur_proc = None;
        self.emit(SimEvent::Message {
            scope: self.cur_scope(),
            text: format!(
                "error: combinational loop detected at t={} — continuous assignments never settle (a signal's value feeds back into its own RHS with no clock in between); simulation stopped\n",
                fmt_time(self.time)
            ),
            time_fs: self.time,
            span: self.cur_span,
            severity: Some(MessageSeverity::Error),
        });
        self.stopped = true;
        self.error_stopped = true;
    }
}
