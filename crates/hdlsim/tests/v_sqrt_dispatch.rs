//! sqrt(real) overload dispatch (bugs 23a/23b).
//!
//! Rule (IEEE 1076.2): with ieee.math_real in scope, `sqrt` with a real
//! argument must evaluate the real square root of the argument's value —
//! in a process statement (23a) and inside a function body (23b). The
//! math_complex complex type has its own distinct overloads; a real call
//! must never be routed to a complex-shaped implementation.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! - 23a: PROC_SQRT must print 9.950377e-01. hdlsim prints 7.035979e-01,
//!   which equals sqrt((0.9901 + 0)/2) — the complex-sqrt formula with the
//!   re field read as 0, i.e. the real argument dispatched to a
//!   complex-sqrt implementation through the global registry.
//! - 23b: FUNC_MAG must print 9.950377e-01. hdlsim prints 'x' and aborts:
//!   the function-body call chain abs > sqrt > complex_to_polar > abs
//!   recurses until the call-depth guard fires.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sqrt_dispatch/tb_sqrt_dispatch.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_sqrt_dispatch"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn sqrt_of_real_in_a_process_uses_the_real_implementation() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("PROC_SQRT=9.950377e-01"),
        "sqrt(0.9901) must be the real square root 9.950377e-01\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn sqrt_of_real_inside_a_function_body_uses_the_real_implementation() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("FUNC_MAG=9.950377e-01"),
        "sqrt(re*re + im*im) inside a function body must be the real \
         square root 9.950377e-01\n{}{}",
        stdout,
        stderr
    );
}
