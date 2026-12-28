//! Loop control statements (EXIT / NEXT) inside a subprogram body must take
//! effect.
//!
//! Rule (IEEE 1076-1993/2008 loop and subprogram rules): an EXIT statement
//! inside a loop exits the innermost enclosing loop (or the labelled one);
//! a NEXT statement starts the next iteration. Where the loop appears — in
//! a process body or in a subprogram (function/procedure) body — must not
//! change this.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all 10 rows passing):
//! - R1/R2: a bare EXIT inside a FUNCTION's for-loop (downto and to) must
//!   end the loop after one iteration; hdlsim runs all 14 iterations (the
//!   EXIT is a no-op).
//! - R3: an EXIT inside an IF inside a FUNCTION's downto-loop must stop at
//!   the hit (6 iterations); hdlsim runs all 14.
//! - R4: the same inside a FUNCTION's while-loop; hdlsim runs to the loop
//!   condition's end.
//! - R5: a NEXT inside an IF inside a FUNCTION's loop must skip exactly one
//!   iteration (13 counted); hdlsim counts all 14 (the NEXT is a no-op).
//! - R6: an EXIT in nested FUNCTION loops must leave both loops after one
//!   counted iteration; hdlsim runs the full 14x14 product (196).
//! - R10 (the census shape): scanning a vector from the top for the first
//!   bit differing from the sign bit and EXITing must return the FIRST hit
//!   (20); hdlsim keeps scanning and returns the LAST hit (17) — this is
//!   the normalization_shift shape of the design whose wrong result made
//!   tb_integer_to_float fail ("Cannot subtract degrees with radians").
//! - Controls R7 (RETURN inside a FUNCTION loop), R8/R9 (EXIT inside an IF
//!   inside a PROCESS loop, both directions) already pass.
//!
//! Census context: the design's integer_to_float normalization function
//! locates the first non-sign bit with IF + EXIT inside a for-loop; with
//! the EXIT ignored it returns the last matching index instead, every
//! fixed-point value is normalized wrong, and the testbench's own units
//! checker asserts "Cannot subtract degrees with radians" at t=5ns while
//! the reference simulator passes the same testbench with zero errors.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_subprogram_loop_exit/subprogram_loop_exit.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "subprogram_loop_exit_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn assert_rows(stdout: &str, stderr: &str, rows: &[(&str, &str)], msg: &str) {
    for (row, why) in rows {
        assert!(stdout.contains(row), "{msg}: {why}\n{stdout}{stderr}");
    }
}

#[test]
fn subprogram_loop_exit_and_next_take_effect() {
    let (stdout, stderr) = run_tb();
    let rows: [(&str, &str); 7] = [
        (
            "R1: true",
            "a bare EXIT inside a FUNCTION's downto for-loop must end the \
             loop after one iteration, not run all 14",
        ),
        (
            "R2: true",
            "a bare EXIT inside a FUNCTION's ascending for-loop must end \
             the loop after one iteration, not run all 14",
        ),
        (
            "R3: true",
            "an EXIT inside an IF inside a FUNCTION's downto-loop must \
             stop at the hit (6 iterations), not run all 14",
        ),
        (
            "R4: true",
            "an EXIT inside an IF inside a FUNCTION's while-loop must stop \
             at the hit (1 iteration), not run to the loop condition's end",
        ),
        (
            "R5: true",
            "a NEXT inside an IF inside a FUNCTION's loop must skip \
             exactly one iteration (13 counted), not count all 14",
        ),
        (
            "R6: true",
            "an EXIT in nested FUNCTION loops must leave both loops after \
             one counted iteration, not run the full 14x14 product (196)",
        ),
        (
            "R10: true",
            "scanning from the top for the first bit differing from the \
             sign bit and EXITing must return the FIRST hit (20), not the \
             last (17)",
        ),
    ];
    assert_rows(
        &stdout,
        &stderr,
        &rows,
        "loop control inside a subprogram body must take effect",
    );
    assert!(
        stdout.contains("SUBPROGRAM_LOOP_EXIT_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn subprogram_loop_exit_controls_pass() {
    let (stdout, stderr) = run_tb();
    let rows: [(&str, &str); 3] = [
        (
            "R7: true",
            "a RETURN inside a FUNCTION loop (control) must return from \
             the function at the hit",
        ),
        (
            "R8: true",
            "an EXIT inside an IF inside a PROCESS downto-loop (control) \
             must end the loop after one iteration",
        ),
        (
            "R9: true",
            "an EXIT inside an IF inside a PROCESS ascending-loop (control) \
             must end the loop after one iteration",
        ),
    ];
    assert_rows(
        &stdout,
        &stderr,
        &rows,
        "subprogram-loop-exit control row must hold",
    );
}
