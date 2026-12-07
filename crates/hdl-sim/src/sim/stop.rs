//! Why a simulation stopped: the first-cause ledger.
//!
//! Every stop site ($finish/$stop, severity failure, an internal guard,
//! the time horizon, an empty event queue, an interrupt) latches its
//! reason — first cause wins — and the CLI's summary line reports it.
//! A run that ends before the requested `--max-time` horizon used to
//! print the same "simulation stopped at t=X" line as a normal run:
//! a truncated census read as a complete one unless someone compared
//! timestamps by hand.

/// The first cause that ended the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// The next event lies beyond the requested `--max-time` horizon:
    /// the normal end of a budgeted run.
    HorizonReached,
    /// No scheduled events remain: the stimulus drained (or died) early.
    EventQueueDrained,
    /// `$finish` / `std.env.finish([status])` from the testbench.
    Finish(Option<i32>),
    /// `$stop` / `std.env.stop` from the testbench.
    Stop,
    /// A report/assert with severity failure aborted the run.
    SeverityFailure(String),
    /// An internal guard stopped the run (delta-cycle limit, zero-delay
    /// loop, recursion, runaway calls, memory). The guard's own `error:`
    /// line already carries the details; this repeats it in one phrase.
    InternalGuard(&'static str),
    /// SIGINT/SIGTERM or `--max-wall`: the interrupt path reports the
    /// reason and exit code itself; the ledger only records that it fired.
    Interrupt,
}

impl std::fmt::Display for StopReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StopReason::HorizonReached => write!(f, "requested time horizon reached"),
            StopReason::EventQueueDrained => write!(f, "no scheduled events remain"),
            StopReason::Finish(Some(s)) => write!(f, "std.env.finish({s})"),
            StopReason::Finish(None) => write!(f, "$finish"),
            StopReason::Stop => write!(f, "$stop requested"),
            StopReason::SeverityFailure(what) => {
                write!(f, "severity failure aborted the run ({what})")
            }
            StopReason::InternalGuard(what) => write!(f, "internal guard: {what}"),
            StopReason::Interrupt => write!(f, "interrupted"),
        }
    }
}

impl Simulator {
    /// Latch the first cause that ended the run; later notes are ignored.
    pub(super) fn note_stop(&mut self, r: StopReason) {
        if self.stop_cause.is_none() {
            self.stop_cause = Some(r);
        }
    }

    /// The first cause that ended the run, if any site recorded one.
    pub fn stop_reason(&self) -> Option<&StopReason> {
        self.stop_cause.as_ref()
    }
}

use super::Simulator;
