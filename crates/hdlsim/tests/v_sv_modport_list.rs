//! A modport direction group may name MULTIPLE members —
//! `modport src (output req, payload, err, input ack);` (IEEE 1800-2017
//! 25.5.4). Each direction prefixes a list of names; a group with one name
//! per direction is a special case. Vendor bus interface definitions use the
//! multi-name form throughout.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: `R1 req=1 payload=5a
//! ack=1`, `DONE`, exit 0). hdlsim currently rejects the file at parse time
//! (`error[E0301]: expected ')' to close the port connections` at the first
//! multi-name group, 26 errors, exit 1).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn modport_direction_group_accepts_multiple_names() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_modport_list/tb_modport_list.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_modport_list"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "multi-name modport direction groups must compile and run\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 req=1 payload=5a ack=1"),
        "members written through the src modport must be visible on the interface\n{stdout}{stderr}"
    );
}
