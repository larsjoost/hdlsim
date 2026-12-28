//! An `always_comb` whose body reads a variable the same process writes
//! (the classic gray-to-binary converter) evaluates once per change of its
//! NON-self-written reads; the self-written variable is excluded from the
//! implicit sensitivity list (IEEE 1800-2017 9.2.2.2.1). Also: a downward
//! `for (int j = 1; j >= 0; j = j - 1)` terminates at -1 — `int` is signed
//! (IEEE 1800-2017 4.2.2), not a 32-bit unsigned that wraps 0-1 to 2^32-1.
//!
//! hdlsim before the fixes: always_comb lowered to an empty sensitivity
//! list ("run once and loop on the body"), and the for-init-declared `int`
//! was unsigned, so the waitless self-reading body exceeded the 100M
//! interpreter-step limit at t=0.
//!
//! Questa 2021.4 ground truth: `CMB t2 bin=1 gray=1`, `CMB t4 bin=3
//! gray=2`, `CMB t6 bin=2 gray=3`, exit 0, "Errors: 0, Warnings: 0".

use std::path::PathBuf;
use std::process::Command;

#[test]
fn always_comb_selfread_evaluates_and_terminates() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_always_comb_selfread/tb_always_comb_selfread.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args([
            "--no-cache",
            "run",
            "--no-aot",
            "--top",
            "tb",
            "--max-time",
            "1us",
            "--max-wall",
            "10s",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    for (line, why) in [
        ("CMB t2 bin=1 gray=1", "gray=3'b001 decodes to bin=1"),
        ("CMB t4 bin=3 gray=2", "gray=3'b010 decodes to bin=3"),
        ("CMB t6 bin=2 gray=3", "gray=3'b011 decodes to bin=2"),
    ] {
        assert!(stdout.contains(line), "{why}\n{stdout}{stderr}");
    }
    // The self-reading comb must terminate (not trip the step limit).
    assert!(
        out.status.success(),
        "always_comb must not spin on its self-written variable\n{stdout}{stderr}"
    );
}
