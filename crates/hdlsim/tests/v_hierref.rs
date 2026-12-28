//! Hierarchical references (`instance.signal`) may read and write a
//! signal or variable of another module through the instance path
//! (Verilog LRM 23.7). The tb must see the DUT's counter increment and a
//! hierarchical poke must change it.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: s=1, p=99): the
//! kernel rejects the reference at compile time with E0401 (unknown
//! identifier 'cnt').

use std::path::PathBuf;
use std::process::Command;

#[test]
fn hierarchical_reference_reads_and_pokes_the_dut_state() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_hierref/tb_hier.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_hier"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("s=1"),
        "the tb must read the DUT's internal counter through the path\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("p=99"),
        "a hierarchical poke must change the DUT's variable\n{}{}",
        stdout,
        stderr
    );
}
