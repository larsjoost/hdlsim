//! 'right/'left must follow the declared range's direction (LRM 1076
//! 16.2.2). The fold hardcoded the descending convention, so `w'right`
//! on an ascending (0 TO n) vector returned the low bound 0 and an
//! attribute-bound slice `w(0 TO w'right - 1)` kept one bit instead of
//! the high n-1 bits.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn range_direction_attributes() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_attr_dir_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_attr_dir"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PASS: ascending 'right slice"),
        "{}",
        stdout
    );
    assert!(
        stdout.contains("PASS: 'left/'right follow both directions"),
        "{}",
        stdout
    );
    assert!(
        stdout.contains("PASS: descending 'left slice"),
        "{}",
        stdout
    );
}
