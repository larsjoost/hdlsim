//! The built-in `ieee.math_complex` package body must actually run.
//! A spec-only package lowers its subprograms as bodiless stubs whose
//! calls silently return the return type's default value (`complex`
//! `(0, 0)`) — the design's debug-chain reference arithmetic computed
//! against zeros. Three defect classes are pinned here:
//!
//! 1. The stdlib spec+body pair: the body's real definitions replace
//!    the spec's stubs in the flattened function pool (the merge keeps
//!    a body ahead of a same-signature stub; two real bodies coexist).
//! 2. The qualified positional record aggregate `COMPLEX'(re, im)`
//!    lowers as a construction (all fields), not a conversion of the
//!    first element only.
//! 3. Operator calls on records dispatch to the user overloads — the
//!    prefix form (`abs z`), the operator-designator form (`"ABS"(z)`),
//!    and unary `-` over a record-typed literal operand (a constant).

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
fn math_complex_operators_compute() {
    let (stdout, stderr, ok) = run_tb("vhdl_cxmath_tb.vhd", "tb_cxmath");
    assert!(ok, "expected exit 0\n{}{}", stdout, stderr);
    // Binary operators on `complex` constants (positionally constructed).
    assert!(
        stdout.contains("mul=(3.000000e+02, -4.000000e+02)"),
        "complex `*` must compute the full product\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("add=(0.000000e+00, 0.000000e+00)"),
        "complex `+` must compute per-field sums\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("div=(-1.000000e+00, 0.000000e+00)"),
        "complex `/` must compute the quotient\n{}{}",
        stdout,
        stderr
    );
    // Unary minus over a record constant (the `-literal` fold must not
    // two's-complement the packed fields).
    assert!(
        stdout.contains("neg=(1.000000e+01, 2.000000e+01)"),
        "unary `-` over a record constant must negate per field\n{}{}",
        stdout,
        stderr
    );
    // abs over a record and the operator-designator call form.
    assert!(
        stdout.contains("abs=2.236068e+01"),
        "abs over a record must run the overload\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("desig=(-1.000000e+01, -2.000000e+01)"),
        "\"ABS\"(z) operator-designator call must dispatch the overload\n{}{}",
        stdout,
        stderr
    );
    // Transcendentals that route through internal operator calls.
    assert!(
        stdout.contains("sqrt=(4.022479e+00"),
        "complex sqrt must compute\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("log=(3.107304e+00"),
        "complex log must compute\n{}{}",
        stdout,
        stderr
    );
}

/// A real constant negated must fold to the negated f64, never the
/// two's-complement of its IEEE-754 bit pattern (`-MATH_PI` folded to
/// 1.38e19 and every `TEMP <= -MATH_PI` angle guard became a tautology,
/// sending the design's ARG walk into a 1M-iteration runaway).
#[test]
fn real_constant_negation_folds_f64() {
    let (stdout, stderr, ok) = run_tb("vhdl_cxmath_tb.vhd", "tb_cxmath");
    assert!(ok, "expected exit 0\n{}{}", stdout, stderr);
    assert!(
        stdout.contains("negpi=-3.141593e+00"),
        "-MATH_PI must fold to the negated f64\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("neghalfpi=-1.570796e+00"),
        "-MATH_PI_OVER_2 must fold to the negated f64\n{}{}",
        stdout,
        stderr
    );
    // The angle-reduction walk: in-range early-returns; out-of-range
    // walks ±2π into (-pi, pi]. 10.0 → 10 - 4π; -10.0 → -10 + 4π.
    assert!(
        stdout.contains("gpv_in=1.743300e+00"),
        "GET_PRINCIPAL_VALUE of an in-range angle must early-return\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("gpv_up=-2.566371e+00"),
        "GET_PRINCIPAL_VALUE must walk -2π into (-pi, pi]\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("gpv_down=2.566371e+00"),
        "GET_PRINCIPAL_VALUE must walk +2π into (-pi, pi]\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn spec_body_package_body_replaces_stub() {
    let (stdout, stderr, ok) = run_tb("vhdl_cxmath_tb.vhd", "tb_pkgbody");
    assert!(ok, "expected exit 0\n{}{}", stdout, stderr);
    // The package spec declares shrink with no body; the body defines it.
    // A call must run the body, not silently return integer's default 0.
    assert!(
        stdout.contains("pkgbody=41"),
        "a package body's function must replace the spec stub\n{}{}",
        stdout,
        stderr
    );
}
