//! CLI exit codes: `hdlsim run` exits 0 when all tests pass and non-zero when
//! a VHDL/Verilog unit test fails (`assert`/`report` severity error|failure,
//! Verilog `$error`/`$fatal`) — so CI and scripts catch failing tests.

use std::process::Command;

fn hdlsim() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hdlsim"))
}

fn run(top: &str, file: &str) -> std::process::Output {
    hdlsim()
        .args(["run", "--no-aot", "--top", top, file])
        .output()
        .expect("hdlsim binary runs")
}

#[test]
fn passing_tests_exit_zero() {
    for (top, f) in [
        ("tb_pass", "tests/fixtures/tb_pass.vhd"),
        ("tb_pass_v", "tests/fixtures/tb_pass.v"),
    ] {
        let out = run(top, f);
        assert!(
            out.status.success(),
            "{}: expected exit 0, got {:?}\n{}",
            f,
            out.status,
            String::from_utf8_lossy(&out.stdout)
        );
    }
}

#[test]
fn failing_tests_exit_nonzero() {
    let cases = [
        (
            "tb_fail_fatal",
            "tests/fixtures/tb_fail_fatal.vhd",
            "assertion failed",
        ),
        ("tb_fail_fatal_v", "tests/fixtures/tb_fail_fatal.v", "FAIL"),
    ];
    for (top, f, needle) in cases {
        let out = run(top, f);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            !out.status.success(),
            "{}: expected non-zero exit, got {:?}\n{}",
            f,
            out.status,
            stdout
        );
        assert!(stdout.contains(needle), "{}: {}", f, stdout);
    }
}

#[test]
fn severity_error_does_not_fail_run() {
    // The vendor verdict rule (Questa parity): assert/report severity
    // error and Verilog $error print in the transcript but never fail the
    // run — only severity failure ($fatal) does.
    for (top, f, line) in [
        (
            "tb_fail_err",
            "tests/fixtures/tb_fail_err.vhd",
            "tb_fail_err.vhd:7: [error] FAIL:",
        ),
        (
            "tb_fail_error",
            "tests/fixtures/tb_fail_error.v",
            "tb_fail_error.v:3: [error] error:",
        ),
    ] {
        let out = run(top, f);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{}: severity error must not fail the run, got {:?}\n{}",
            f,
            out.status,
            stdout
        );
        assert!(stdout.contains(line), "{}: {}", f, stdout);
        assert!(!stdout.contains("FAILED"), "{}: {}", f, stdout);
    }
}

#[test]
fn finish_status_becomes_exit_code() {
    // VHDL-2008 std.env.finish(status): the argument is the exit code.
    let out = run("tb_finish_status", "tests/fixtures/tb_finish_status.vhd");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("PASS"),
        "fixture should pass before finishing:\n{}",
        stdout
    );
    assert_eq!(
        out.status.code(),
        Some(3),
        "std.env.finish(3) must exit 3\n{}",
        stdout
    );
    // The transcript must name the tb-chosen code: exit 2 in hdlsim's own
    // contract means usage error, so an unexplained non-zero exit from a
    // passing tb reads as a simulator bug.
    assert!(
        stdout.contains("std.env.finish(3)"),
        "transcript should name the testbench-chosen exit code:\n{}",
        stdout
    );
}

#[test]
fn verilog_finish_arg_is_not_exit_code() {
    // Verilog $finish(1): the argument is a diagnostic level, not a status —
    // the run still exits 0.
    let out = run("tb_finish_v_arg", "tests/fixtures/tb_finish_v_arg.v");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("PASS"),
        "fixture should pass before finishing:\n{}",
        stdout
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "$finish(1) must not turn into exit code 1\n{}",
        stdout
    );
}

#[test]
fn finish_status_inside_procedure_becomes_exit_code() {
    // report + std.env.finish(status) inside a user procedure: the status
    // is the exit code, the procedure's report is visible, and statements
    // after the call in the same activation do not run.
    let out = run("tb_proc_finish", "tests/fixtures/vhdl_proc_finish_tb.vhd");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("PROC RAN"), "{}", stdout);
    assert!(
        !stdout.contains("AFTER FINISH"),
        "statements after finish must not run:\n{}",
        stdout
    );
    assert_eq!(
        out.status.code(),
        Some(3),
        "std.env.finish(3) inside a procedure must exit 3\n{}",
        stdout
    );
}

#[test]
fn procedure_parameter_reaches_nested_finish() {
    // wrap(2) → quit(code) → std.env.finish(code): bare-name arguments pass
    // through nested procedure frames and the parameter becomes the status.
    let out = run(
        "tb_proc_param_finish",
        "tests/fixtures/vhdl_proc_param_finish_tb.vhd",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(2),
        "nested finish(parameter) must exit 2\n{}",
        stdout
    );
}

#[test]
fn user_errors_print_no_report_hint() {
    // The issue-reporting hint fires only for internal tool errors (guard
    // stops, panics). User-level diagnostics — usage errors, failed tests,
    // compile errors — end with their own one-line summary and must not
    // suggest uploading sources publicly via `--report`.

    // Usage error (exit 2): no hint.
    let out = hdlsim().args(["frobnicate"]).output().expect("runs");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("issues/new"), "{}", err);
    assert!(!err.contains("hdlsim bundle"), "{}", err);

    // Failing simulation (exit 1, severity failure): no hint — this is a
    // design bug, not a tool defect.
    let out = run("tb_fail_fatal", "tests/fixtures/tb_fail_fatal.vhd");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("issues/new"), "{}", err);

    // Compile error (exit 1): no hint.
    let out = hdlsim()
        .args(["check", "/nonexistent.vhd"])
        .output()
        .expect("runs");
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("issues/new"), "{}", err);

    // Passing run: no hint.
    let out = run("tb_pass", "tests/fixtures/tb_pass.vhd");
    assert!(out.status.success());
    assert!(!String::from_utf8_lossy(&out.stderr).contains("issues/new"));
}

#[test]
fn internal_guard_stop_prints_report_hint() {
    // A delta-cycle limit stop is an internal guard — the tool detected a
    // condition it cannot resolve. This is exactly the case the hint is for.
    let dir = std::env::temp_dir().join("hdlsim_hint_delta_loop.vhd");
    std::fs::write(
        &dir,
        "entity tb_hint_delta is\nend entity;\narchitecture sim of tb_hint_delta is\nbegin\n  p : PROCESS IS\n  BEGIN\n    LOOP\n      WAIT FOR 0 ns;\n    END LOOP;\n  END PROCESS p;\nend architecture;\n",
    )
    .expect("write fixture");
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_hint_delta",
            "--max-time",
            "1ms",
        ])
        .arg(&dir)
        .output()
        .expect("runs");
    let _ = std::fs::remove_file(&dir);
    assert!(!out.status.success());
    // The guard's error line is on stdout (transcript); the hint is on stderr.
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stdout.contains("delta-cycle limit exceeded"), "{}", stdout);
    assert!(stderr.contains("issues/new"), "{}", stderr);
    assert!(stderr.contains("hdlsim bundle"), "{}", stderr);
}

#[test]
fn design_finish_exit_prints_no_report_hint() {
    // A testbench's own std.env.finish(status) chooses the exit code — that
    // is the tb author's verdict, not an hdlsim failure, so the
    // "to report this … open an issue" hint (and with it any automatic
    // issue filing) must not fire for it.
    let out = run("tb_proc_finish", "tests/fixtures/vhdl_proc_finish_tb.vhd");
    assert_eq!(out.status.code(), Some(3));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("to report this"), "{}", err);
    assert!(!err.contains("issues/new"), "{}", err);
}
