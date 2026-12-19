//! Transcript observer shared by `run`, `debug`, and `do`: prints
//! `$display`/`report` messages to stdout like a simulator transcript.

use super::span_loc;
use hdl_sim::{Observer, SimEvent};
use hdl_syntax::source::Span;

/// Prints `$display`/`report` messages to stdout, like a simulator transcript.
/// Failure/warning lines that carry a source span are prefixed with
/// `file:line: `, so the transcript line is a jump-to location (the span is
/// resolved through the compilation's `SourceDb`).
pub(crate) struct Transcript {
    db: hdl_syntax::source::SourceDb,
}

impl Transcript {
    pub(crate) fn new(db: hdl_syntax::source::SourceDb) -> Transcript {
        Transcript { db }
    }

    /// `file:line: ` prefix for a span, or "" when the span is unknown.
    fn loc(db: &hdl_syntax::source::SourceDb, span: Option<hdl_syntax::source::Span>) -> String {
        match span {
            Some(sp) => format!("{}: ", span_loc(db, sp)),
            None => String::new(),
        }
    }
}

impl Transcript {
    /// One located message line — `file:line: [severity] body (at scope)` —
    /// painted by severity level. The explicit tag keeps the level legible
    /// without color; the scope suffix names the emitting instance path
    /// (matches signal names) so a duplicated component is attributable.
    fn located_message(
        &self,
        color: bool,
        span: Option<Span>,
        sev: hdl_sim::MessageSeverity,
        text: &str,
        scope: Option<&String>,
    ) -> String {
        // The kernel marks note/warning report text with a leading ": " —
        // drop it under the location.
        let body = text.strip_prefix(": ").unwrap_or(text);
        let (line, nl) = body.strip_suffix('\n').map_or((body, ""), |l| (l, "\n"));
        let at = scope.map(|s| format!(" (at {s})")).unwrap_or_default();
        let located = format!(
            "{}[{}] {}{}{}",
            Self::loc(&self.db, span),
            sev.name(),
            line,
            at,
            nl
        );
        match sev {
            hdl_sim::MessageSeverity::Error | hdl_sim::MessageSeverity::Failure => {
                hdl_syntax::diagnostic::paint(color, "1;31", &located)
            }
            hdl_sim::MessageSeverity::Warning => {
                hdl_syntax::diagnostic::paint(color, "1;33", &located)
            }
            hdl_sim::MessageSeverity::Note => located,
        }
    }
}

impl Observer for Transcript {
    fn wants_stmt_exec(&self) -> bool {
        false
    }
    fn wants_signal_changes(&self) -> bool {
        false
    }
    fn on_event(&mut self, ev: &SimEvent) {
        if hdl_sim::transcript_json() {
            self.on_event_json(ev);
            return;
        }
        // `color_enabled` is only consulted for message lines: with the
        // default color mode it reads NO_COLOR and probes the terminal per
        // call, and this observer sees one event per timestamp — hoisting
        // it here cost ~10% of a long plain run.
        if let SimEvent::Message {
            text,
            span,
            severity,
            scope,
            ..
        } = ev
        {
            let color = hdl_syntax::diagnostic::color_enabled();
            // Legacy text sniff for lines without an explicit severity —
            // kernel guards predate the field, and replayed .hwf transcripts
            // lose it (like the span). Their level is in the text.
            let t = text.trim_start();
            let sniffed = if t.starts_with("error")
                || t.starts_with("fatal")
                || t.contains("assertion failed")
            {
                Some(hdl_sim::MessageSeverity::Error)
            } else if t.starts_with("warning") {
                Some(hdl_sim::MessageSeverity::Warning)
            } else {
                None
            };
            match severity.or(sniffed) {
                Some(sev) => {
                    let painted = self.located_message(color, *span, sev, text, scope.as_ref());
                    print!("{}", painted);
                }
                // Plain transcript text ($display, textio echo) stays raw.
                None => print!("{}", text),
            }
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }
        // TestFailed is not printed here: its text also arrives as a
        // Message (colorized above) — printing both would duplicate it.
    }
}

impl Transcript {
    /// JSON Lines rendering of transcript events: one object per line, so
    /// agents can parse run output without scraping prose or stripping ANSI.
    /// The JSON writers live in `transcript_json` — this dispatches to them.
    fn on_event_json(&mut self, ev: &SimEvent) {
        match ev {
            SimEvent::Message {
                text,
                time_fs,
                span,
                severity,
                scope,
            } => {
                let loc = span.map(|sp| span_loc(&self.db, sp));
                let sev = severity.map(|s| s.name()).unwrap_or("note");
                println!(
                    "{}",
                    super::transcript_json::message_event(
                        *time_fs,
                        sev,
                        text,
                        loc.as_deref(),
                        scope.as_deref(),
                    )
                );
            }
            SimEvent::TestFailed {
                text,
                time_fs,
                span,
                scope,
            } => {
                let loc = span.map(|sp| span_loc(&self.db, sp));
                println!(
                    "{}",
                    super::transcript_json::failure_event(
                        *time_fs,
                        text,
                        loc.as_deref(),
                        scope.as_deref(),
                    )
                );
            }
            _ => {}
        }
        use std::io::Write;
        let _ = std::io::stdout().flush();
    }
}
