//! A real type conversion whose argument is a subprogram call must convert
//! the call's VALUE (integer -> real), not reinterpret its bits, when
//! evaluated as an elaboration-time constant expression.
//!
//! Rule (LRM 1076-1993 §7.5, §7.4): C(T, E) converts the value of E to the
//! target type; constant (and variable-initializer) expressions are
//! evaluated at elaboration time with the same semantics as run-time
//! evaluation of the same expression.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! - REAL_CONV = 1.0   — hdlsim yields 4.940656e-324, the f64 whose bit
//!   pattern is the integer 1: the constant evaluator transmutes the
//!   callee's integer result into the real's storage instead of converting.
//!   The callee must actually execute (a loop or recursion step) for the
//!   transmute to appear; a call that returns without executing (fact(0))
//!   converts correctly.
//! - CODE_CONST = 318  — hdlsim yields -1: a downstream constant that
//!   divides by the transmuted conversion produces +inf, and natural(+inf)
//!   becomes the -1 sentinel.
//! - RUNTIME = 1.0, CODE_RT = 318 — run-time evaluation of the same
//!   expressions is correct (green controls).
//!
//! Census context: a design's atan look-up-table constant builds a
//! per-term table through `y / real(factorial(term))` in a constant
//! initializer; term 0 (factorial(0), loop skipped) builds correctly while
//! term 1 (factorial(1), loop executes) degenerates, dropping the Taylor
//! correction term and shifting every atan2 result by up to ~4%.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_conv_call_const");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_conv_call_const"])
        .arg(dir.join("scale_pkg.vhd"))
        .arg(dir.join("tb_conv_call_const.vhd"))
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn real_conversion_of_call_in_constant_init_converts_the_value() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("REAL_CONV=1.000000e+00"),
        "real(fact(1)) as a constant must convert the callee's value to \
         1.0, not reinterpret its bits\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("CODE_CONST=318"),
        "a downstream constant that divides by real(fact(1)) must evaluate \
         to 318, not the natural(+inf) sentinel\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn call_that_executes_converts_like_runtime_and_loop_skipped_call() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("RUNTIME=1.000000e+00"),
        "control: run-time real(fact(1)) must convert correctly\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("CODE_RT=318"),
        "control: run-time scaled_code(100, 128) must evaluate to 318\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("CTRL_FACT0=1.000000e+00"),
        "control: real(fact(0)) as a constant (callee executes nothing) \
         must convert correctly\n{}{}",
        stdout,
        stderr
    );
}
