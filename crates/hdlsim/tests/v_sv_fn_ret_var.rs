//! A function's implicit return variable is a function-local object —
//! references to the function's own name inside its body bind to the return
//! slot, not to module-scope signals (IEEE 1800-2017 13.4 functions; 13.3
//! function return value). A runtime call must return the computed value and
//! leave module signals untouched.
//!
//! **[EXPECTED-RED] intentionally red** — see PR body. Current hdlsim binds
//! the return-variable references to module signal #0 positionally (the
//! first declared module signal, `first_reg`): the call executes
//! `first_reg := 0; first_reg := first_reg + 1` four times on the 1-bit reg
//! and returns 0 instead of 4.
//!
//! Questa 2021.4 ground truth: `FRV BEFORE first=1 second=1`,
//! `FRV RESULT=4`, `FRV AFTER first=1 second=1`, exit 0.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn function_return_var_binds_to_the_return_slot_not_module_signal_zero() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_fn_ret_var/tb_fn_ret_var.sv");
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
        stdout.contains("FRV RESULT=4"),
        "the function call must return 4 (its return-variable references must bind to the return slot, not module signal #0)\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("FRV AFTER first=1 second=1"),
        "the function call must leave module signals untouched (currently it clobbers module signal #0)\n{stdout}{stderr}"
    );
}
