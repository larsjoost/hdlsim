//! A module port of INTERFACE type with a modport — `pkt_bus_if.dst b` — is
//! connected by passing an interface instance (IEEE 1800-2017 25.2/25.3),
//! and members are selected through the port (`b.data`). Parameterized
//! interfaces are the vendor bus-interface shape (`interface i #(parameter
//! W = 8); ...`).
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: `R1 got=c3 valid=1`,
//! `DONE`, exit 0, 0 errors). hdlsim currently rejects the file at parse
//! time (`error[E0301]: expected ')' to close the port connections` at the
//! modport-typed port, 19 errors, exit 1).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn interface_typed_port_carries_the_instance() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_iface_port/tb_iface_port.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_iface_port"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "an interface-typed port connected to an interface instance must compile and run\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 got=c3 valid=1"),
        "the sink must read what the tb wrote through the interface\n{stdout}{stderr}"
    );
}
