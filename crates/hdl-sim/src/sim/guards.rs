//! The internal error guards that latch while evaluating and report at the
//! pump level: function-recursion depth, the per-activation function-call
//! runaway budget, and the graceful memory guard. Each latches (or stops)
//! from deep inside `&self` evaluation, and its report is emitted later
//! from `&mut self` context.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::stop;
use super::{LatchedReport, Simulator};
use crate::events::{MessageSeverity, SimEvent};
use crate::sim::value_util::string_of;
use hdl_ir::fmt_time;
use hdl_ir::{Expr, Value};

impl Simulator {
    /// Severity-failure abort gate. Default: emit the abort diagnostic and
    /// stop the run (`stopped` + stop ledger). With `--no-abort-on-failure`
    /// the failure was already recorded via `fail` (the run still exits 1
    /// through the FAILED summary), so only a continuing note is emitted and
    /// the census run keeps going.
    pub(super) fn abort_on_severity_failure(&mut self, what: String) {
        if self.no_abort_on_failure {
            self.emit_severity_message(
                format!(
                    "severity failure at t={} recorded; continuing (--no-abort-on-failure)\n",
                    fmt_time(self.time)
                ),
                self.cur_span,
                MessageSeverity::Warning,
            );
            return;
        }
        self.emit_severity_message(
            format!(
                "error: severity failure at t={}; simulation aborted\n",
                fmt_time(self.time)
            ),
            self.cur_span,
            MessageSeverity::Error,
        );
        self.stopped = true;
        self.note_stop(stop::StopReason::SeverityFailure(what));
    }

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
            self.note_stop(stop::StopReason::InternalGuard(
                "function call depth exceeded",
            ));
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
            self.note_stop(stop::StopReason::InternalGuard(
                "function call limit exceeded",
            ));
            return true;
        }
        false
    }

    /// Latch a tripped loop guard (`exec_for`'s 1M-iteration ceiling): the
    /// loop did not converge and its result is truncated. Callable from
    /// `&self` evaluation contexts (the runners); the pump drains the latch
    /// as a warning.
    pub(super) fn note_loop_guard(&self, fname: &str) {
        *self
            .loop_guard_hits
            .borrow_mut()
            .entry(fname.to_string())
            .or_insert(0) += 1;
    }

    /// Drain latched loop-guard trips as warnings (once per function name).
    pub(super) fn report_loop_guards(&mut self) {
        let hits = std::mem::take(&mut *self.loop_guard_hits.borrow_mut());
        for (name, n) in hits {
            self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!(
                    "warning: loop iteration limit (1000000) exceeded {n} time(s) in function '{name}' at t={} — the loop did not converge and its result is truncated\n",
                    fmt_time(self.time)
                ),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Warning),
            });
        }
    }

    /// Latch a call executed into a bodiless (interface-only) subprogram
    /// stub: the empty body silently returns the default value of the
    /// return type. Callable from `&self` evaluation contexts; the pump
    /// drains the latch as a warning, once per function name.
    pub(super) fn note_no_body_call(&self, fname: &str) {
        *self
            .no_body_calls
            .borrow_mut()
            .entry(fname.to_string())
            .or_insert(0) += 1;
    }

    /// Drain latched bodiless-stub calls as warnings (once per name).
    pub(super) fn report_no_body_calls(&mut self) {
        let hits = std::mem::take(&mut *self.no_body_calls.borrow_mut());
        for (name, n) in hits {
            self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!(
                    "warning: subprogram '{name}' has no body (declared without one, e.g. in a spec-only package) — it returned the default value of its return type ({n} call(s), first at t={})\n",
                    fmt_time(self.time)
                ),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Warning),
            });
        }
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
        self.note_stop(stop::StopReason::InternalGuard("memory limit exceeded"));
        false
    }

    /// Latch a report/assert statement fired inside a subprogram body
    /// (`FnRunner` holds only `&Simulator`, so it cannot emit): decodes the
    /// condition/message/severity exactly like `systask_assert` does and
    /// pushes `(text, severity)` onto `fn_reports` for the pump to drain.
    /// An X condition does not fire (same "definitely false" rule).
    pub(super) fn latch_fn_report(
        &self,
        name: &str,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
        span: Option<hdl_syntax::source::Span>,
    ) {
        let is_assert = name == "assert";
        if is_assert {
            let ok = args
                .first()
                .map(|a| self.eval_expr(a, locals).to_u64() != Some(0));
            if ok.unwrap_or(true) {
                return;
            }
        }
        // Arg layouts: `assert [cond, msg, severity]` (msg/severity
        // optional), `report [msg, severity]` (severity optional).
        let (msg_i, sev_i) = if is_assert { (1, 2) } else { (0, 1) };
        let msg = args
            .get(msg_i)
            .map(|a| string_of(&self.eval_expr(a, locals)))
            .unwrap_or_default();
        let severity = args
            .get(sev_i)
            .and_then(|a| MessageSeverity::from_name(&string_of(&self.eval_expr(a, locals))))
            .unwrap_or(if is_assert {
                MessageSeverity::Error
            } else {
                MessageSeverity::Note
            });
        let text = if is_assert {
            format!("assertion failed at t={}: {}\n", fmt_time(self.time), msg)
        } else {
            format!("{}{}\n", if msg.is_empty() { "" } else { ": " }, msg)
        };
        self.fn_reports.borrow_mut().push(LatchedReport {
            text,
            severity,
            span: span.or(self.cur_span),
            scope: self.cur_scope(),
        });
    }

    /// Drain the subprogram-body reports latched by
    /// [`Simulator::latch_fn_report`], mirroring the process-context
    /// assert semantics (systask_assert): only failure records a test
    /// failure and aborts ("severity failure ... simulation aborted")
    /// unless `--no-abort-on-failure` was given; error-severity reports
    /// (e.g. the 1076.2 disk's ARCTAN(0.0, 0.0) undetermined assert)
    /// print and let the run continue. Returns true only when the run
    /// must stop.
    pub(super) fn report_fn_reports(&mut self) -> bool {
        let reports = std::mem::take(&mut *self.fn_reports.borrow_mut());
        if reports.is_empty() {
            return false;
        }
        let mut abort = false;
        for LatchedReport {
            text,
            severity,
            span,
            scope,
        } in reports
        {
            self.emit(SimEvent::Message {
                scope: scope.clone(),
                text: text.clone(),
                time_fs: self.time,
                span,
                severity: Some(severity),
            });
            if severity == MessageSeverity::Failure {
                abort |= self.report_latched_failure(text.trim_end(), span, scope);
            }
        }
        abort
    }

    /// The failure-severity half of a latched report: record the test
    /// failure with its fire-time location, then either continue under
    /// `--no-abort-on-failure` (a warning note marks it) or stop the run.
    /// Returns true when the run must stop.
    fn report_latched_failure(
        &mut self,
        text: &str,
        span: Option<hdl_syntax::source::Span>,
        scope: Option<String>,
    ) -> bool {
        self.fail_in(text.to_string(), span, scope.clone());
        if self.no_abort_on_failure {
            self.emit(SimEvent::Message {
                scope,
                text: format!(
                    "severity failure at t={} recorded; continuing (--no-abort-on-failure)\n",
                    fmt_time(self.time)
                ),
                time_fs: self.time,
                span,
                severity: Some(MessageSeverity::Warning),
            });
            return false;
        }
        self.emit(SimEvent::Message {
            scope,
            text: format!(
                "error: severity failure at t={}; simulation stopped\n",
                fmt_time(self.time)
            ),
            time_fs: self.time,
            span,
            severity: Some(MessageSeverity::Error),
        });
        self.stopped = true;
        self.note_stop(stop::StopReason::SeverityFailure(text.to_string()));
        true
    }
}
