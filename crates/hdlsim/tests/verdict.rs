//! Run verdict lines: `hdlsim run` prints PASSED on a complete run (so
//! success is greppable rather than inferred from the absence of FAILED)
//! and INCOMPLETE when a `--max-time` bound truncates the run with events
//! still pending — a truncated run must not read as a silent green.

use std::process::Command;

fn hdlsim() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hdlsim"))
}

fn run(args: &[&str]) -> std::process::Output {
    hdlsim().args(args).output().expect("hdlsim binary runs")
}

#[test]
fn passing_run_prints_passed_verdict() {
    // A testbench that calls std.env.finish: the run completed.
    let out = run(&[
        "run",
        "--no-aot",
        "--top",
        "tb_pass",
        "tests/fixtures/tb_pass.vhd",
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", stdout);
    assert!(
        stdout.contains("hdlsim: PASSED — 0 failure(s)"),
        "expected PASSED verdict:\n{}",
        stdout
    );
    assert!(
        !stdout.contains("INCOMPLETE"),
        "complete run must not print INCOMPLETE:\n{}",
        stdout
    );
}

#[test]
fn passed_verdict_counts_assertions() {
    // A self-checking testbench with assertions: the verdict names how
    // many were evaluated, so "0 assertions" is itself visible as a red
    // flag rather than hidden.
    let out = run(&[
        "run",
        "--no-aot",
        "--top",
        "tb_gaps",
        "tests/fixtures/vhdl_gaps_tb.vhd",
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", stdout);
    assert!(
        stdout.contains("PASSED") && stdout.contains("assertion(s) evaluated"),
        "expected PASSED with assertion count:\n{}",
        stdout
    );
    // The fixture has 5 assertions; the count must be non-zero.
    assert!(
        !stdout.contains("(0 assertion(s) evaluated)"),
        "fixture has assertions; count must be non-zero:\n{}",
        stdout
    );
}

#[test]
fn max_time_truncation_prints_incomplete() {
    // A forever-clock testbench bounded by --max-time: events remain
    // beyond the horizon, so the testbench did not finish.
    let out = run(&[
        "run",
        "--no-aot",
        "--top",
        "endless_tb",
        "--max-time",
        "5us",
        "tests/fixtures/endless_tb.vhd",
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("hdlsim: INCOMPLETE"),
        "truncated run must print INCOMPLETE:\n{}",
        stdout
    );
    assert!(
        stdout.contains("did not finish"),
        "INCOMPLETE must say the testbench did not finish:\n{}",
        stdout
    );
    assert!(
        !stdout.contains("hdlsim: PASSED"),
        "truncated run must not print PASSED:\n{}",
        stdout
    );
}

#[test]
fn finish_before_max_time_still_passed() {
    // --max-time is given but the testbench finishes before the horizon:
    // the stop reason is $finish, not HorizonReached, so the verdict is
    // PASSED — the bound did not truncate anything.
    let out = run(&[
        "run",
        "--no-aot",
        "--top",
        "tb_pass",
        "--max-time",
        "10us",
        "tests/fixtures/tb_pass.vhd",
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", stdout);
    assert!(
        stdout.contains("hdlsim: PASSED"),
        "finish before horizon must print PASSED:\n{}",
        stdout
    );
    assert!(
        !stdout.contains("INCOMPLETE"),
        "finish before horizon must not print INCOMPLETE:\n{}",
        stdout
    );
}

#[test]
fn incomplete_keeps_exit_zero() {
    // INCOMPLETE is a verdict line, not a failure: the exit code stays 0
    // for compatibility. (A future PR may introduce exit 3; that decision
    // is documented in docs/debug-ux-proposal.md item 1.)
    let out = run(&[
        "run",
        "--no-aot",
        "--top",
        "endless_tb",
        "--max-time",
        "5us",
        "tests/fixtures/endless_tb.vhd",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "INCOMPLETE keeps exit 0 for compatibility:\n{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn failing_run_prints_failed_not_passed() {
    // A failing test prints FAILED (exit 1), never PASSED.
    let out = run(&[
        "run",
        "--no-aot",
        "--top",
        "tb_fail_fatal",
        "tests/fixtures/tb_fail_fatal.vhd",
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success(), "{}", stdout);
    assert!(stdout.contains("FAILED"), "{}", stdout);
    assert!(
        !stdout.contains("hdlsim: PASSED"),
        "failing run must not print PASSED:\n{}",
        stdout
    );
}

#[test]
fn no_verdict_on_interrupt() {
    // --max-wall expiry exits 124 via the interrupt path, which returns
    // before the verdict line: the interrupt's own message is the verdict.
    let out = run(&[
        "run",
        "--no-aot",
        "--top",
        "endless_tb",
        "--max-wall",
        "1s",
        "tests/fixtures/endless_tb.vhd",
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(124), "{}", stdout);
    assert!(
        !stdout.contains("hdlsim: PASSED") && !stdout.contains("hdlsim: INCOMPLETE"),
        "interrupt path must not print a verdict line:\n{}",
        stdout
    );
}
