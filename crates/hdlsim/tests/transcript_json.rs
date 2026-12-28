//! `--transcript-format json`: run output as JSON Lines — one object per
//! transcript event (message, failure, stop, verdict) — so agents parse run
//! output without scraping prose or stripping ANSI escapes.

use std::process::Command;

fn hdlsim() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hdlsim"))
}

fn run_json(args: &[&str]) -> (i32, Vec<serde_json::Value>) {
    let out = hdlsim()
        .arg("--transcript-format")
        .arg("json")
        .args(args)
        .output()
        .expect("runs");
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let events: Vec<serde_json::Value> = stdout
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| {
            serde_json::from_str(l)
                .unwrap_or_else(|e| panic!("line is not valid JSON: {e}\nline: {l}"))
        })
        .collect();
    (code, events)
}

#[test]
fn passing_run_emits_message_stop_and_passed_verdict() {
    let (code, events) = run_json(&[
        "run",
        "--no-aot",
        "--top",
        "tb_pass",
        "tests/fixtures/tb_pass.vhd",
    ]);
    assert_eq!(code, 0);

    let kinds: Vec<&str> = events
        .iter()
        .map(|e| e["kind"].as_str().unwrap_or(""))
        .collect();
    assert!(
        kinds.contains(&"message"),
        "expected a message event: {kinds:?}"
    );
    assert!(kinds.contains(&"stop"), "expected a stop event: {kinds:?}");
    assert!(
        kinds.contains(&"verdict"),
        "expected a verdict event: {kinds:?}"
    );

    let verdict = events
        .iter()
        .find(|e| e["kind"] == "verdict")
        .expect("verdict present");
    assert_eq!(verdict["status"], "passed");
    assert_eq!(verdict["failures"], 0);
}

#[test]
fn failing_run_emits_failure_and_failed_verdict() {
    let (code, events) = run_json(&[
        "run",
        "--no-aot",
        "--top",
        "tb_fail_fatal",
        "tests/fixtures/tb_fail_fatal.vhd",
    ]);
    assert_eq!(code, 1);

    let failure = events
        .iter()
        .find(|e| e["kind"] == "failure")
        .expect("failure event present");
    assert!(failure["message"]
        .as_str()
        .unwrap_or("")
        .contains("assertion failed"));
    assert!(failure["location"]
        .as_str()
        .unwrap_or("")
        .contains("tb_fail_fatal.vhd"));

    let verdict = events
        .iter()
        .find(|e| e["kind"] == "verdict")
        .expect("verdict present");
    assert_eq!(verdict["status"], "failed");
    assert_eq!(verdict["failures"], 1);
    assert!(verdict["first"]
        .as_str()
        .unwrap_or("")
        .contains("tb_fail_fatal.vhd"));
}

#[test]
fn truncated_run_emits_incomplete_verdict() {
    let (code, events) = run_json(&[
        "run",
        "--no-aot",
        "--top",
        "endless_tb",
        "--max-time",
        "5us",
        "tests/fixtures/endless_tb.vhd",
    ]);
    assert_eq!(code, 0);

    let verdict = events
        .iter()
        .find(|e| e["kind"] == "verdict")
        .expect("verdict present");
    assert_eq!(verdict["status"], "incomplete");
}

#[test]
fn stop_event_carries_reason_and_design_size() {
    let (_, events) = run_json(&[
        "run",
        "--no-aot",
        "--top",
        "tb_pass",
        "tests/fixtures/tb_pass.vhd",
    ]);
    let stop = events
        .iter()
        .find(|e| e["kind"] == "stop")
        .expect("stop event present");
    assert!(stop["time_fs"].is_number());
    assert!(stop["signals"].is_number());
    assert!(stop["processes"].is_number());
    assert!(stop["reason"].as_str().unwrap_or("").contains("finish"));
}

#[test]
fn message_event_carries_severity_location_and_scope() {
    let (_, events) = run_json(&[
        "run",
        "--no-aot",
        "--top",
        "tb_pass",
        "tests/fixtures/tb_pass.vhd",
    ]);
    let msg = events
        .iter()
        .find(|e| e["kind"] == "message")
        .expect("message event present");
    assert_eq!(msg["severity"], "note");
    assert!(msg["location"]
        .as_str()
        .unwrap_or("")
        .contains("tb_pass.vhd"));
    assert!(msg["text"].as_str().unwrap_or("").contains("PASS"));
    // The kernel's leading ": " prefix is stripped, matching the human renderer.
    assert!(!msg["text"].as_str().unwrap_or("").starts_with(": "));
}

#[test]
fn human_format_is_the_default() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_pass",
            "tests/fixtures/tb_pass.vhd",
        ])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("hdlsim: PASSED"),
        "default format is human prose: {stdout}"
    );
    assert!(
        !stdout.contains("\"kind\""),
        "default format has no JSON: {stdout}"
    );
}

#[test]
fn invalid_format_value_exits_2() {
    let out = hdlsim()
        .args([
            "--transcript-format",
            "xml",
            "run",
            "--no-aot",
            "--top",
            "tb_pass",
        ])
        .output()
        .expect("runs");
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("expected human|json"), "{stderr}");
}

#[test]
fn flag_works_after_subcommand() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_pass",
            "--transcript-format",
            "json",
            "tests/fixtures/tb_pass.vhd",
        ])
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"kind\":\"verdict\""),
        "flag after subcommand arms JSON: {stdout}"
    );
}
