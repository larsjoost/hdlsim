//! Unary `+`/`-` binds looser than `**`: the LRM 1076 §7.2 grammar makes
//! a simple_expression `[sign] term`, so the sign applies to the whole
//! term and `- 2 ** 4` is −(2**4) = −16, never (−2)**4 = +16. The
//! parser's unary arm consumed its operand at the primary level, so the
//! sign folded into the `**` base — and the saturate idiom
//! `arg < - 2 ** (w - 1)` compared against +2**(w−1), making every
//! in-range value take the lower-saturation branch and return the
//! wrapped −2**(w−1) (the last sccore-math complex_integer_exp CORDIC
//! failure: (−65536, −65536) instead of (65535, 0)).
//!
//! unary_pow_prec.vhd reports the folded constant, the same idiom
//! through a function formal (not lower-time foldable), and a saturate
//! at the in-range boundary value 2**(w−1)−1. The expected lines are the
//! Questa 2021.4 output for the same design (differential ground truth):
//!
//!   neg_pow const = -16
//!   sat_lo(65535, 17) = 65535
//!   neg_pow fn = -16
//!
//! Regressed (sign folded into the base):
//!   neg_pow const = 16
//!   sat_lo(65535, 17) = -65536
//!   neg_pow fn = 16

use std::path::PathBuf;
use std::process::Command;

fn run_probe() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_unary_pow_prec/unary_pow_prec.vhd");
    // Run from the workspace root: keeps the parse cache in one place
    // for all fixture tests.
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "unary_pow_prec"])
        .arg(&f)
        .current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .output()
        .expect("runs");
    // Report notes land on stdout; diagnostics on stderr.
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn unary_minus_binds_looser_than_pow() {
    let (stdout, _stderr) = run_probe();
    let expected = "neg_pow const = -16";
    assert!(
        stdout.contains(expected),
        "- 2 ** 4 must be -(2**4) = -16\nexpected substring: {expected}\nstdout:\n{stdout}"
    );
}

#[test]
fn unary_minus_through_a_formal_binds_looser_than_pow() {
    let (stdout, _stderr) = run_probe();
    let expected = "neg_pow fn = -16";
    assert!(
        stdout.contains(expected),
        "the same idiom through a runtime formal must stay -16\nexpected substring: {expected}\nstdout:\n{stdout}"
    );
}

#[test]
fn saturate_lower_bound_uses_negative_full_scale() {
    // The real-world shape: `arg < - 2 ** (w - 1)` must compare against
    // -65536, so the in-range value 65535 passes through untouched.
    let (stdout, _stderr) = run_probe();
    let expected = "sat_lo(65535, 17) = 65535";
    assert!(
        stdout.contains(expected),
        "saturate lower bound must be negative full scale\nexpected substring: {expected}\nstdout:\n{stdout}"
    );
}
