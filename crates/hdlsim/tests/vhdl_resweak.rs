//! Multi-driver std_logic resolution must follow the LRM table's
//! weak-strength rows: strong dominates weak, weak values survive 'Z'
//! (VHDL LRM 4.3.2 / the std_logic_1164 resolution table).
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: R1='0', R4='L',
//! R5='H', R6='W'): the kernel's resolution collapses '0'-vs-'H' to 'X'
//! and every weak-vs-'Z' row to 'Z'.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn std_logic_resolution_keeps_the_weak_rows() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_resweak/tb_resweak.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_resweak"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    for expect in ["R1='0'", "R2='1'", "R3='X'", "R4='L'", "R5='H'", "R6='W'"] {
        assert!(
            stdout.contains(expect),
            "resolution table row ({})\n{}{}",
            expect,
            stdout,
            stderr
        );
    }
}
