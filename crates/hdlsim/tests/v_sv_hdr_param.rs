//! Module and interface header parameter lists WITHOUT the `parameter`
//! keyword — `#(N = 8)` (IEEE 1800-2017 A.2.1.1 / A.1.3; the list item is a
//! bare `param_assignment`). Vendor busdef code uses the bare form
//! throughout.
//!
//! Questa 2021.4 ground truth: `R1 q=a7a7`, `R2 wbits=5`, `DONE`, exit 0
//! (previously hdlsim's lowerer skipped the first bare header param, so
//! every range bound on it failed with `error[E0401]: unknown identifier
//! 'N'`/`AW`).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn bare_header_params_are_in_scope_for_ranges() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_hdr_param/tb_hdr_param.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_fx_hdr_param"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "bare header parameters must compile and run\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 q=a7a7"),
        "ranges over bare header params must size and connect like Questa\n{stdout}{stderr}"
    );
}
