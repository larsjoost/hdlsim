//! An SV interface defined in a separate `.svh` file from its users (IEEE
//! 1800-2017 25.x; the vendor XPM xpm_fifo.sv uses busdef interfaces
//! shipped exactly this way): the templates are cross-file state, and
//! `.svh` sources are first-class Verilog.
//!
//! Questa 2021.4 ground truth (vlog the .svh, then the users, then run):
//! `R1 q=c0de`, `DONE`, exit 0. Previously the interface templates were
//! per-file state — every member access in the user file failed with
//! `error[E0401]: unknown identifier 'TDATA'`, and `.svh` files were
//! rejected outright (`E0501 unknown file extension`).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn interface_template_from_svh_resolves_for_member_access() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_sv_iface_cross");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_fx_cross"])
        .arg(dir.join("tb_iface_cross.sv"))
        .arg(dir.join("pkg/fxt_stream.svh"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "an interface from a separate .svh must resolve for its users\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 q=c0de"),
        "member access through an .svh interface must match Questa\n{stdout}{stderr}"
    );
}

#[test]
fn interface_template_resolves_across_mapped_libraries() {
    // The design flow: the interface file is found through a mapped library
    // (`-L`), not named on the command line — the lowerer reports the
    // missing template, the manager resolves it as a design unit, compiles
    // its file, and re-lowers the user.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_sv_iface_cross");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args([
            "check",
            "--no-cache",
            "-L",
            &format!("fxtlib={}", dir.join("pkg").display()),
        ])
        .arg(dir.join("tb_iface_cross.sv"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "a user file must resolve its interface through a mapped library\n{stdout}{stderr}"
    );
}
