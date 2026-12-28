//! An unconstrained port adopts the actual's bounds (LRM 4.5/5.3) and
//! carries the actual's values: with din bound to a (3 downto 1) signal
//! holding "101", din reads "101" and dout (same bounds, L=1 H=3)
//! receives '1''0''1'.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: L=1 H=3,
//! V='1''0''1'): the kernel adopts the bounds but reads X's — the
//! actual's data never reaches the formal (V='X''X''X').

use std::path::PathBuf;
use std::process::Command;

#[test]
fn unconstrained_port_carries_the_actuals_values() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_portrange/tb_portrange.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_portrange"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("L=1 H=3"),
        "the output port must adopt the actual's bounds (3 downto 1)\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("V='1''0''1'"),
        "the actual's values must reach the formal\n{}{}",
        stdout,
        stderr
    );
}
