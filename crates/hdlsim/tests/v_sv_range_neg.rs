//! A packed range bound is a SIGNED int expression (IEEE 1800-2017 7.4.2):
//! `logic [W-1:0]` with W = 0 folds to `[-1:0]`, a TWO-bit vector — not
//! 2^32 bits, not zero-width. Vendor busdef interfaces declare exactly this
//! for their zero-config user-width members.
//!
//! Questa 2021.4 ground truth: `R1 a=5a`, `R2 z=10`, `DONE`, exit 0
//! (previously hdlsim computed the width from the unsigned fold of `0-1`,
//! so sim-init tried to allocate ~4096 MB per such member and refused with
//! a `--max-signal-mb` error).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn negative_range_bounds_size_as_signed_widths() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_range_neg/tb_range_neg.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_fx_range_neg"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "a [-1:0] member must allocate as 2 bits, not wrap\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 a=5a") && stdout.contains("R2 z=10"),
        "the [-1:0] width must be 2 like Questa's $bits\n{stdout}{stderr}"
    );
}
