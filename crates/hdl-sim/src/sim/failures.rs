//! First-failure bookkeeping: what the CLI's FAILED summary reports.
//!
//! Child module of `sim` so it can read the kernel's private fields (the
//! same pattern as `sim/introspect.rs`): `fail` latches the FIRST failure's
//! statement span and instance scope — later failures must not overwrite
//! them — and the accessors hand both to the CLI after the run, when the
//! transcript's per-failure lines are long gone.

use super::Simulator;
use crate::events::SimEvent;
use hdl_syntax::source::Span;

impl Simulator {
    /// Record a test failure (emits [`SimEvent::TestFailed`], latching its
    /// statement span + instance scope for the CLI summary). The location
    /// comes from the active context — statement execution sites.
    pub(super) fn fail(&mut self, text: String) {
        self.fail_in(text, self.cur_span, self.cur_scope());
    }

    /// Same as [`fail`] with an explicit fire-time location: the latched
    /// subprogram reports drain from the pump's latch gates, after the
    /// firing process is gone, so their span and scope ride in the latch.
    pub(super) fn fail_in(&mut self, text: String, span: Option<Span>, scope: Option<String>) {
        self.failures += 1;
        if self.first_failure_span.is_none() {
            self.first_failure_span = span;
        }
        if self.first_failure_scope.is_none() {
            self.first_failure_scope = scope.clone();
        }
        self.emit(SimEvent::TestFailed {
            text,
            time_fs: self.time,
            span,
            scope,
        });
    }

    /// Span of the first test failure's statement, if any failed — the CLI
    /// prints it in the FAILED summary so a failure has a jump-to location.
    pub fn first_failure_span(&self) -> Option<Span> {
        self.first_failure_span
    }

    /// Instance path the first test failure executed in, if any failed and
    /// the path was available — the CLI prints it in the FAILED summary so a
    /// failure inside a duplicated component is attributable. Matches the
    /// signal-name prefix of the same scope (`None` at the top level).
    pub fn first_failure_scope(&self) -> Option<&str> {
        self.first_failure_scope.as_deref()
    }
}
