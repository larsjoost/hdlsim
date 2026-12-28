//! wait(expr) releases when the condition becomes true (bug 27).
//!
//! Rule (IEEE 1800 9.4.4): wait(expr) blocks until expr evaluates true.
//! With en rising at 6ns, the waiting block must release, print W1=1, and
//! finish.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! W1=1 must print. hdlsim produces no output — the wait never releases
//! and the run runs to its time bound.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn wait_expression_releases_when_the_condition_becomes_true() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_wait_expr/tb_wait_expr.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_wait_expr",
            "--max-time",
            "1us",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("W1=1"),
        "wait(en == 1) must release when en rises\n{}{}",
        stdout,
        stderr
    );
}
