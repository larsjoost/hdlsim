//! A real-typed field of a folded record constant must fold to a real
//! literal, not a bit-slice. The record-aggregate constant fold drops
//! the `Value` real flag (`ce_sel` bit-slices), so a field pulled
//! through record-field → array-index → record-aggregate inlining
//! (`C_ALPHA : real := C_PARAMETERS.alpha`) reached the IR as a raw f64
//! bit pattern: `real'image` printed the integer 4581998289683761594
//! (0x3F96872B020C49BA, the bits of 0.022) and the golden-model
//! arithmetic multiplied garbage. The lowering now folds a real field
//! of a constant record as `Expr::Real` (both the chain-walk route and
//! the legacy selected-name route), falling back to the plain slice
//! when any field bit is unknown.

use std::path::PathBuf;
use std::process::Command;

fn run_tb(fixture: &str, top: &str) -> (String, String, bool) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture);
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", top])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.success(),
    )
}

#[test]
fn record_const_real_field_folds_as_real() {
    let (stdout, stderr, ok) = run_tb("vhdl_realfield_tb.vhd", "tb_realfield");
    assert!(ok, "expected exit 0\n{}{}", stdout, stderr);
    for line in [
        "A=2.200000e-02",
        "B=2.200000e-02",
        "M=4.400000e-02",
        "N=5.000000e-02",
    ] {
        assert!(
            stdout.contains(line),
            "expected '{line}' in output\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        !stdout.contains("4581998289683761594"),
        "raw f64 bit pattern leaked as an integer\n{}{}",
        stdout,
        stderr
    );
}
