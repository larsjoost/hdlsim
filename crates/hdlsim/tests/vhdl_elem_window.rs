//! A slice over one element of a memory-backed array of constrained
//! ascending vectors must index the element's value layout (element k of an
//! ascending element is value bit W-1-k). An LSB-placed mapping mirrors the
//! windows ((0 to 31) landing in the element's low half).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn mem_element_slice_window_places_msb_first() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_elem_window_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_elemwin"])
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
        stdout.contains("PASS: element window placement"),
        "{}",
        stdout
    );
}
