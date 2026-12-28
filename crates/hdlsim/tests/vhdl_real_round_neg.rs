//! Regression test: the const-evaluator's real-to-integer conversion must
//! wrap a negative rounded value to its two's-complement encoding. Casting
//! the rounded f64 straight to u64 saturated every negative to 0, so
//! `integer(floor(-0.801))` folded to 0 instead of -1 — and the math
//! design's float pack routines (which derive a binary exponent through
//! `integer(floor(log2(x)))` for x < 1) built every sub-unity constant
//! record with a +1 exponent bias and a halved mantissa.

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{}", name))
}

/// `integer(floor(-0.801))` folds to -1, `integer(floor(0.801))` to 0.
#[test]
fn const_integer_of_negative_real_rounds_negative() {
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "tb"])
        .arg(fixture("vhdl_real_round_neg_tb.vhd"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "negative real round must fold to -1, run said:\n{stdout}"
    );
    assert!(stdout.contains("neg=-1"), "{stdout}");
    assert!(stdout.contains("posfloor=0"), "{stdout}");
    assert!(!stdout.contains("FAILED"), "{stdout}");
}
