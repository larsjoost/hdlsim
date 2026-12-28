//! Infix "*" over complex operands that are not plain variable slots
//! (bugs 24a/24b).
//!
//! Rule (IEEE 1076.2): math_complex's "*" must compute the componentwise
//! complex product for any operand form — variables, aggregate literals,
//! or field selects of a constant array element. The operand's form must
//! not change the result.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! - 24a: `complex'(1.5,-2.0) * complex'(3.0,4.0)` must yield
//!   (12.5, 0.0). hdlsim yields (x, x): the multiply lowers to a native op
//!   on the packed record bits for aggregate operands.
//! - 24b: `ABS` of that product must yield 12.5. hdlsim yields 'x'.
//! - 24c: the same product with the operands being field selects of a
//!   constant array element must yield (12.5, 0.0). hdlsim yields (x, x).
//!
//! Whole-record CONSTANTs multiply correctly in hdlsim (compile-time
//! fold), so they are not part of this spec.
//!
//! Census context: this is the tb_complex_mul family — the design tb's
//! reference product `C_TEST_VECTOR(i).a * C_TEST_VECTOR(i).b` (constant
//! array field selects) collapses to garbage, failing the compare.
//!
//! Fixer note: an earlier attempt to extend the call-operand record pinning
//! (memory #484, unary-only) to infix sites hung elaboration in the
//! call-suspends scan (hundreds of frames through candidate bodies). The
//! infix fix must address the scan cost as part of the change.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_cmul_operands/tb_cmul_operands.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_cmul_operands"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn complex_multiply_on_aggregate_literals_computes_the_product() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("AGG_D=1.250000e+01,0.000000e+00"),
        "literal * literal must be (12.5, 0.0)\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("ABS_AGG=1.250000e+01"),
        "ABS of the product must be 12.5\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn complex_multiply_on_constants_computes_the_product() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("ARR_D=1.250000e+01,0.000000e+00"),
        "constant array field selects as operands must multiply to (12.5, 0.0)\n{}{}",
        stdout,
        stderr
    );
}
