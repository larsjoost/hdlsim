//! JSON Lines rendering of transcript events for `--transcript-format json`.
//! One object per line on stdout, so agents parse run output without
//! scraping prose or stripping ANSI escapes. Shared by `run`, `debug`, and
//! the parallel driver — the human-format counterparts live at each call
//! site; this module is the single JSON writer.

use hdl_sim::Simulator;

/// Render the simulation-stop event: time, design size, and stop reason.
pub(super) fn stop_event(sim: &Simulator, partitions: Option<usize>) -> String {
    let mut obj = format!(
        "{{\"kind\":\"stop\",\"time_fs\":{},\"signals\":{},\"processes\":{}",
        sim.time(),
        sim.flat().signals.len(),
        sim.flat().procs.len()
    );
    if let Some(p) = partitions {
        obj.push_str(&format!(",\"partitions\":{}", p));
    }
    if let Some(reason) = sim.stop_reason() {
        obj.push_str(&format!(
            ",\"reason\":\"{}\"",
            hdl_sim::json_escape(&reason.to_string())
        ));
    }
    obj.push('}');
    obj
}

/// Render the run verdict: passed, incomplete, or failed.
pub(super) fn verdict_event(
    status: &str,
    failures: u64,
    assertions: u64,
    first: Option<&str>,
) -> String {
    let mut obj = format!(
        "{{\"kind\":\"verdict\",\"status\":\"{}\",\"failures\":{},\"assertions_evaluated\":{}",
        status, failures, assertions
    );
    if let Some(first) = first {
        obj.push_str(&format!(",\"first\":\"{}\"", hdl_sim::json_escape(first)));
    }
    obj.push('}');
    obj
}

/// Print the run's verdict line in the armed format. Human: PASSED /
/// INCOMPLETE prose. JSON: a verdict object. Shared by `run` and `debug`.
pub(super) fn print_verdict(sim: &Simulator) {
    let failures = sim.failures();
    let asserts = sim.assertions_evaluated();
    if hdl_sim::transcript_json() {
        let status = match sim.stop_reason() {
            Some(hdl_sim::StopReason::HorizonReached) => "incomplete",
            _ => "passed",
        };
        println!("{}", verdict_event(status, failures, asserts, None));
        return;
    }
    match sim.stop_reason() {
        Some(hdl_sim::StopReason::HorizonReached) => {
            let pending = if sim.has_pending_events() {
                "; events still pending"
            } else {
                ""
            };
            println!(
                "hdlsim: INCOMPLETE — {} failure(s), {} assertion(s) evaluated, \
                 but the testbench did not finish (max-time reached{})",
                failures, asserts, pending
            );
        }
        _ => {
            println!(
                "hdlsim: PASSED — {} failure(s) ({} assertion(s) evaluated)",
                failures, asserts
            );
        }
    }
}

/// Print the FAILED verdict in the armed format. Returns the exit code (1).
/// `first` is the jump-to location of the first failure, when known.
pub(super) fn print_failed_verdict(failures: u64, assertions: u64, first: Option<&str>) {
    if hdl_sim::transcript_json() {
        println!("{}", verdict_event("failed", failures, assertions, first));
        return;
    }
    let mut msg = format!("hdlsim: FAILED — {} test failure(s)", failures);
    if let Some(first) = first {
        msg = format!("{} (first at {})", msg, first);
    }
    println!(
        "{}",
        hdl_syntax::diagnostic::paint(hdl_syntax::diagnostic::color_enabled(), "1;31", &msg)
    );
}

/// Render a transcript message event.
pub(super) fn message_event(
    time_fs: u64,
    severity: &str,
    text: &str,
    location: Option<&str>,
    scope: Option<&str>,
) -> String {
    let body = text.strip_prefix(": ").unwrap_or(text);
    let body = body.trim_end_matches('\n');
    let mut obj = format!(
        "{{\"kind\":\"message\",\"time_fs\":{},\"severity\":\"{}\",\"text\":\"{}\"",
        time_fs,
        severity,
        hdl_sim::json_escape(body)
    );
    if let Some(loc) = location {
        obj.push_str(&format!(",\"location\":\"{}\"", hdl_sim::json_escape(loc)));
    }
    if let Some(scope) = scope {
        obj.push_str(&format!(",\"scope\":\"{}\"", hdl_sim::json_escape(scope)));
    }
    obj.push('}');
    obj
}

/// Render a test-failure event.
pub(super) fn failure_event(
    time_fs: u64,
    message: &str,
    location: Option<&str>,
    scope: Option<&str>,
) -> String {
    let mut obj = format!(
        "{{\"kind\":\"failure\",\"time_fs\":{},\"message\":\"{}\"",
        time_fs,
        hdl_sim::json_escape(message)
    );
    if let Some(loc) = location {
        obj.push_str(&format!(",\"location\":\"{}\"", hdl_sim::json_escape(loc)));
    }
    if let Some(scope) = scope {
        obj.push_str(&format!(",\"scope\":\"{}\"", hdl_sim::json_escape(scope)));
    }
    obj.push('}');
    obj
}
