//! Infix operator calls between visible overloaded declarations must
//! resolve by the actuals' types, and an array overload's body must
//! resolve its element calls to the element overload.
//!
//! Rule (LRM 1076-1993 §12.5.2, §2.3): each call site binds per-formal on
//! the actual's type; an elem_t/real actual matches the elem_t-formal
//! overload even when an array-of-elem_t-formal overload of the same
//! operator name is visible. The body of the array overload divides each
//! element, so its element call must pick the element overload and the
//! chain must terminate.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! - IDX_SCALE = (3.0, 4.0)  — named-call control: a named call with an
//!   indexed-name actual already dispatches on the element type mark
//!   (verified green on both simulators).
//! - ELEM_DIV = (1.5, 2.0)   — hdlsim returns (x, x): the infix call
//!   picks the array overload for the element actual (a record read as a
//!   one-element array yields metavals).
//! - ARR_DIV = (1.0, -2.0)(3.0, 4.0) — hdlsim returns (x, x)(x, x) and
//!   then dies on the 200-nested-call guard: the array overload's body
//!   re-enters the array overload ('/' > '/' > …), so element-wise
//!   operator chains of this shape never terminate.
//!
//! Census context: a design's DSP reference model computes a Fourier
//! transform through an array-of-record '/' overload whose body divides
//! each element; under hdlsim the element call re-enters the array
//! overload and the run stops on the call-depth guard partway through the
//! sweep. The reference simulator runs the same sweep to completion.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_op_overload_dispatch/tb_op_overload_dispatch.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_op_overload_dispatch"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn infix_elem_division_with_visible_array_overload_picks_the_element_overload() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("ELEM_DIV=(1.500000e+00,2.000000e+00)"),
        "an infix elem_t / real call must bind the element overload even \
         with an array-of-elem_t '/' overload visible\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn infix_array_division_body_resolves_element_calls_and_terminates() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("ARR_DIV=(1.000000e+00,-2.000000e+00)(3.000000e+00,4.000000e+00)"),
        "the array overload's body must resolve its element call to the \
         element overload and terminate\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn named_call_with_indexed_name_actual_picks_the_element_overload() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("IDX_SCALE=(3.000000e+00,4.000000e+00)"),
        "control: a named call with an indexed-name actual must dispatch on \
         the element type mark\n{}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PASS"),
        "the process must run to completion\n{}{}",
        stdout,
        stderr
    );
}
