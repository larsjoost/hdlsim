//! User-written resolution functions (bug 25).
//!
//! Rule (LRM 1076): a resolved subtype's resolution function receives the
//! array of ALL current driver values and its result is the resolved value;
//! the last driver's transaction must not bypass it.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! with a wired-OR resolution function, a signal driven with IV_1 and IV_0
//! must resolve to IV_1, and one driven with IV_1 and IV_X must resolve to
//! IV_1. hdlsim reports the last driver's value (iv_0, iv_x) — the function
//! result is not used.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_resfn/tb_resfn.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_resfn"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn user_resolution_function_resolves_over_all_drivers() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("R1=iv_1"),
        "wired-OR of IV_1 and IV_0 must be IV_1\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("S1=iv_1"),
        "wired-OR of IV_1 and IV_X must be IV_1\n{}{}",
        stdout,
        stderr
    );
}
