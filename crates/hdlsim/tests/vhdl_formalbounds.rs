//! An unconstrained array formal adopts the actual's exact bounds — a
//! slice actual keeps its own range inside the subprogram (VHDL LRM
//! 2.3.1.1 / 3.2.1.1).
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: L=7, R=3, SUM=12):
//! the kernel normalizes a downto-slice actual to (length-1 downto 0),
//! so 'left/'right inside the subprogram see 4/0 instead of 7/3.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn unconstrained_formal_adopts_the_slice_bounds() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_formalbounds/tb_sliceformal.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_sliceformal"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    for expect in ["L=7", "R=3", "LEN=5", "SUM=12"] {
        assert!(
            stdout.contains(expect),
            "the formal must carry the actual slice's own bounds ({})\n{}{}",
            expect,
            stdout,
            stderr
        );
    }
}
