//! conv_signed over a record-field slice must zero-extend an unsigned
//! field: the argument's signedness comes from the field's declared
//! type (the innermost Sel over the record signal identifies the field
//! by its bit window), not the `_ => true` fallback — which
//! sign-extended a set-MSB mantissa slice and negated the value.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn conv_signed_field_slice_zero_extends() {
    let f =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_convs_field_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_convs_field"])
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
        stdout.contains("PASS: conv_signed(field slice) zero-extends"),
        "{}",
        stdout
    );
}
