//! Resolution of a net with one strong driver and one z driver (Verilog
//! LRM 5.4 tables): a single strong 1 wins over z — the net reads 1.
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: y=1): the kernel
//! resolves the net to z — the z driver wins over the strong driver.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn one_strong_driver_wins_over_a_z_driver() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_tristate/tb_tri.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_tri"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("y=1"),
        "one strong 1 and one z driver must resolve to 1\n{}{}",
        stdout,
        stderr
    );
}
