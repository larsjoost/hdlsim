//! A subprogram-local array variable must map indexes per its declared
//! range, and RETURN must copy it exactly.
//!
//! Rule (IEEE 1076-1993/2008 subprogram semantics): a variable of an
//! unconstrained array type declared inside a function — whether its range
//! comes from the parameter's range attribute or an explicit discrete
//! range — is an ordinary array variable: `result_v(i)` addresses element
//! i per the declared direction, `'left`/`'right`/`'low`/`'high` follow
//! the declaration, and RETURN copies the value so the caller's result
//! equals the local, element for element.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all 9 rows passing, 0 errors):
//! - R1 (explicit local + literal loop), R2 (whole-variable assign),
//!   R3 (parameter-'range local + loop), R6 (downto-directed parameter),
//!   R7 (record-element array): the returned array is element-REVERSED —
//!   the caller reads (30, 20, 10) where the local holds (10, 20, 30).
//! - R4: an internal read of the lowest slot after the element-wise loop
//!   returns the highest element's value.
//! - R5 (evidence row): the parameter's 'range attribute used as the
//!   local's subtype indication resolves to a BIT range — for a 3-element
//!   array of 64-bit reals the bounds become 191 downto 0 instead of the
//!   parameter's 0 to 2.
//! - R9: the reversed result propagates into a signal assigned from the
//!   function call.
//! - Control R8: a process-local array variable (both directions) maps
//!   indexes correctly — the defect is subprogram-specific.
//!
//! Census context: the sccore math package's conv_float_array
//! (VARIABLE result_v : float_array_t(arg'range); element-wise conv_float
//! loop; RETURN result_v) feeds every array-of-float port in the
//! taylor/sin/cos/to-polar/tone-generator testbench family; under hdlsim
//! the converted array arrives element-reversed and those testbenches
//! fail with zero-valued outputs (tb_float_taylor_series 21,
//! tb_float_cos 203, tb_float_sin_bundle 674, tb_complex_float_to_polar
//! 374 checks), while the reference simulator passes each testbench with
//! zero errors.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_func_local_array_return/func_local_array_return.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--top", "func_local_array_return_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The red rows: the expected transcript line and the rule it pins (see
/// the module docs for the full bug-spec context). R8 is the control's.
const READBACK_ROWS: [(&str, &str); 8] = [
    (
        "R1: true",
        "a function-local array variable with an explicit range must \
         return element order 0,1,2",
    ),
    (
        "R2: true",
        "a whole-variable assign into a parameter-ranged local must \
         return the parameter's element order",
    ),
    (
        "R3: true",
        "an element-wise loop into a parameter-ranged local must \
         return the parameter's element order",
    ),
    (
        "R4: true",
        "an internal read of the local's lowest slot must return the \
         parameter's lowest element",
    ),
    (
        "R5: true",
        "the parameter's 'range used as the local's subtype indication \
         must resolve to the parameter's element bounds, not a bit \
         range",
    ),
    (
        "R6: true",
        "a downto-directed parameter must return per its own direction",
    ),
    (
        "R7: true",
        "an array-of-records element type must return per its declared \
         range",
    ),
    (
        "R9: true",
        "a signal assigned from the function call must hold the \
         function's element order",
    ),
];

#[test]
fn func_local_array_return_copies_exactly() {
    let (stdout, stderr) = run_tb();
    for (row, why) in READBACK_ROWS {
        assert!(
            stdout.contains(row),
            "a subprogram-local array variable must map indexes per its \
             declared range and RETURN must copy it exactly: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("FUNC_LOCAL_ARRAY_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn func_local_array_return_control_passes() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("R8: true"),
        "a process-local array variable in both directions (control) must \
         map indexes correctly\n{}{}",
        stdout,
        stderr
    );
}
