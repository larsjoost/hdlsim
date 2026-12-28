//! `(* ... *)` attributes attach to individual ANSI module ports — the
//! attribute precedes the port's direction (IEEE 1800-2017 5.12), the shape
//! vendor IP uses to annotate bus interfaces. Module-level attributes are
//! already covered by the parser unit tests; the PORT-level placement is the
//! gap. Attributes are annotations: they must not change elaboration or
//! simulation.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: `R1 taps=1111`, `DONE`,
//! exit 0). hdlsim currently rejects the file at parse time
//! (`error[E0301]: expected port name` at the first attributed port, 5
//! errors, exit 1).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn attributes_on_module_ports_are_annotations() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_port_attr/tb_port_attr.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_port_attr"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "port-level attributes must not block compilation\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 taps=1111"),
        "the module behind the attributes must elaborate and simulate\n{stdout}{stderr}"
    );
}
