//! A constant function call in a localparam initializer folds at elaboration
//! (IEEE 1800-2017 13.4.3 constant function calls; 6.20.2 localparam) and a
//! generate-if on the result selects the branch the folded value demands
//! (1800-2017 27.5).
//!
//! **[EXPECTED-RED] intentionally red** — see PR body. Current hdlsim folds
//! the call to X; the generate condition `UNITS == 2` is false and the ELSE
//! branch elaborates instead of the correct one.
//!
//! Questa 2021.4 ground truth: `CFC BRANCH=two UNITS=2`, exit 0.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn constant_function_call_folds_and_selects_the_generate_branch() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_const_fn_call/tb_const_fn_call.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args(["--no-cache", "run", "--top", "tb"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "the fixture must compile and run\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("CFC BRANCH=two UNITS=2"),
        "the constant call must fold to 2 and the generate-if must elaborate the matching branch (currently the call folds to X and the else branch wins)\n{stdout}{stderr}"
    );
}
