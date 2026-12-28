//! VHDL-2008 to_string on std_logic_vector must return the vector's bits
//! MSW-first, MSB-first (LRM 16.6.2): to_string(x"AB") is "10101011".
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: BIN=10101011): the
//! kernel's to_string returns the wrong bit pattern (11010101) while
//! to_hstring on the same value is correct ("AB") — an internal bit-order
//! slip in the to_string path only.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn to_string_std_logic_vector_returns_bits_msb_first() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_tostring/tb_tostring.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_tostring"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("BIN=10101011"),
        "to_string(x\"AB\") must be 10101011\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("HEX=AB"),
        "to_hstring(x\"AB\") must be AB\n{}{}",
        stdout,
        stderr
    );
}
