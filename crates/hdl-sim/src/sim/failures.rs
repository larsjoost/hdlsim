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
    /// span + instance scope for the CLI summary).
    pub(super) fn fail(&mut self, text: String) {
        self.failures += 1;
        if self.first_failure_span.is_none() {
            self.first_failure_span = self.cur_span;
        }
        if self.first_failure_scope.is_none() {
            self.first_failure_scope = self.cur_scope();
        }
        self.emit(SimEvent::TestFailed {
            text,
            time_fs: self.time,
            span: self.cur_span,
            scope: self.cur_scope(),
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
