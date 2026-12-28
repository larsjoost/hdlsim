//! Element writes into a record field through a resolved-SUBTYPE type
//! mark: the subtype's mark must resolve the field's recorded element
//! shape (low bound, direction, element width) from the base record, so
//! an array field ranged `1 to N` addresses element 1 first. Falling
//! back to a zero low bound mirrors the window, and index `N` folds to
//! -1 — the nested-slice write then panics on add overflow.
//!
//! Reference (Questa 2021.4): R1: MARK='1''0''0''1' (element writes at
//! the subtype's positions 1 and 4), R2–R4 at defaults.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn resolved_record_subtype_mark_keeps_field_element_shape() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vhdl_rec_subtype_field/tb_rec_subtype_field.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args([
            "--no-cache",
            "run",
            "--no-aot",
            "--top",
            "fx_rec_subtype_field",
            "--max-time",
            "30ns",
            "--max-wall",
            "10s",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        stdout.contains("R1: MARK='1''0''0''1'"),
        "element writes through the subtype mark must land at the field's own low bound\n{stdout}{stderr}"
    );
    assert!(
        out.status.success(),
        "the element write must not panic on a negative folded slice offset\n{stdout}{stderr}"
    );
}
