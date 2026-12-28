//! `--no-abort-on-failure`: a severity failure records a test failure but
//! does not stop the run, so one census pass reports every failing assert
//! instead of only the first. The exit code stays 1 either way (FAILED
//! summary), so CI behavior is unchanged.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run(extra: &[&str]) -> Output {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tb_no_abort.vhd");
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_no_abort"])
        .args(extra)
        .arg(&f);
    c.output().expect("runs")
}

#[test]
fn severity_failure_aborts_by_default() {
    let out = run(&[]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("FIRST_FAIL"), "{stdout}{stderr}");
    assert!(
        !stdout.contains("AFTER_FIRST"),
        "run must stop at the first failure by default: {stdout}{stderr}"
    );
    assert!(
        stdout.contains("FAILED — 1 test failure(s)"),
        "{stdout}{stderr}"
    );
}

#[test]
fn no_abort_on_failure_reports_every_failure_in_one_run() {
    let out = run(&["--no-abort-on-failure"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stdout}{stderr}");
    for marker in ["FIRST_FAIL", "AFTER_FIRST", "SECOND_FAIL", "AFTER_SECOND"] {
        assert!(
            stdout.contains(marker),
            "missing {marker}: {stdout}{stderr}"
        );
    }
    assert!(
        stdout.contains("FAILED — 2 test failure(s)"),
        "{stdout}{stderr}"
    );
}
