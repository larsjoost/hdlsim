//! User-package record operators must accept constant array-element field
//! selects as operands (bug 30).
//!
//! Rule (LRM 1076.2-1996 std math-complex shape, re-derived with invented
//! names): a user-declared infix "*" on a record type computes the complex
//! product for ANY operand form — plain constants, aggregate literals,
//! variables, and field selects of a constant array element alike. The
//! named-call form ("*"(a, b)) and the infix form (a * b) must agree.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! the named call and the infix product over constant array-element field
//! selects must both yield the mathematical product (0.9801,0.0 and
//! 0.41,-0.11). hdlsim returns 0.0,0.0 for the named call and 0.0 plus
//! packed-bit garbage for the infix form — the operand's form changes the
//! operator's result. Constants, aggregate literals, and variables are
//! correct in hdlsim and asserted as guards.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_pkgop/tb_pkgop.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_pkgop"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn report_line(out: &str, tag: &str) -> String {
    out.lines()
        .find(|l| l.contains(&format!("{tag}=")))
        .and_then(|l| l.split(&format!("{tag}=")).nth(1))
        .unwrap_or("missing")
        .to_string()
}

#[test]
fn user_pkg_op_constant_array_field_selects() {
    let (stdout, _stderr) = run_tb();
    // Guards: forms hdlsim already computes correctly.
    assert_eq!(report_line(&stdout, "CON"), "7.000000e+00,1.000000e+00");
    assert_eq!(report_line(&stdout, "LIT"), "1.250000e+01,0.000000e+00");
    assert_eq!(report_line(&stdout, "VAR"), "9.801000e-01,0.000000e+00");
    // The bug: named call on constant array-element field selects.
    assert_eq!(report_line(&stdout, "DIR"), "9.801000e-01,0.000000e+00");
    // The bug: infix product on the same operand form.
    assert_eq!(report_line(&stdout, "ARR"), "4.100000e-01,-1.100000e-01");
}
