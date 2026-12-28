//! A `localparam` inside a function body is in scope for the FOLLOWING
//! local declarations' ranges and the body's loop bounds (IEEE 1800-2017
//! 6.20.2 / 13.4; function_item_declaration includes
//! local_parameter_declaration). Vendor XPM helpers declare loop strides
//! this way.
//!
//! Questa 2021.4 ground truth: `R1 q=b4`, `DONE`, exit 0 (previously hdlsim
//! dropped function-body ParamDecl nodes entirely, so the stride name was
//! `error[E0401]: unknown identifier` in the loop bounds and ranges).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn function_local_localparams_scope_over_later_locals_and_loops() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_fn_localparam/tb_fn_localparam.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_fx_fnloc"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "function-body localparams must compile and run\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 q=b4"),
        "loops over a function-local localparam stride must match Questa (0xB4 >> 2 = 0x2D, pairwise bit swap = 0xB4)\n{stdout}{stderr}"
    );
}
