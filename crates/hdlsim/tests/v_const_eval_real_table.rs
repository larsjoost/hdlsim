//! Constant-evaluated functions must evaluate user math tables correctly.
//!
//! Rule (IEEE 1076-1993/2008 elaboration rules): a signal or constant
//! initializer is an elaboration-time expression, and a function called
//! there must evaluate exactly as it does at runtime. A function-local
//! CONSTANT array of REAL elements is an ordinary local constant: reading
//! C_LN_TAB(j) inside the function must return the j-th element, and the
//! function result must be the table's mathematical value — both in a
//! plain record constant, in an array signal initializer, and at runtime.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all 7 rows passing):
//! - R1 (the census shape): an array signal initializer
//!   `SIGNAL memory_i : memory_t := populate_memory`, where populate_memory
//!   runs a conv chain whose normalization reads a function-local REAL
//!   table, must produce the correct encoding for every element — entry
//!   512 (1/1.5) must carry exponent 126 and mantissa 0xAAAAAB (11184811).
//!   hdlsim currently yields X fields for the initialized elements.
//! - R3: the end-to-end reciprocal assembly consuming that LUT
//!   (a = 3.0 → q = 1/3) must read the live LUT entry; hdlsim propagates
//!   the X entry into q.
//! - R7: the LUT entry's REAL value field must participate in arithmetic
//!   (|entry − 2/3| < 1e-4), not only in report rendering.
//! - Controls R2 (a record CONSTANT through the same conv chain),
//!   R4 (the same conv chain at runtime), R5 (a runtime read of the REAL
//!   table through ln) and R6 (a function-local INTEGER table at
//!   elaboration) already pass.
//!
//! Census context: a floating-point unit's reciprocal lookup table is
//! populated at elaboration (`SIGNAL memory_i : memory_t := populate_memory`)
//! by a conv chain whose normalization uses a user math_real package's
//! LOG2/FLOOR, backed by function-local REAL tables in the IEEE 1076.2
//! reference-implementation style. With the table reads mis-evaluated the
//! reciprocal returns ~2/3 of the expected value (the checker reports
//! 3.0/3.0 = 2.499969, a constant +149.99% error) while the reference
//! simulator passes the same testbench with zero errors.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_const_eval_real_table/const_eval_real_table.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "const_eval_real_table"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn const_eval_real_table_array_initializer_encodes_entries() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R1=true",
            "an array signal initializer running a conv chain over a \
             function-local REAL table must encode entry 512 as exp 126 / \
             mantissa 11184811 (0xAAAAAB), not X",
        ),
        (
            "R3=true",
            "the reciprocal assembly consuming the elaboration-time LUT \
             must yield q = 1/3 for a = 3.0, not the propagated X entry",
        ),
        (
            "R7=true",
            "the LUT entry's REAL value field must participate in \
             arithmetic (|entry − 2/3| < 1e-4), not only in report \
             rendering",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "constant-evaluated functions must evaluate user math tables \
             correctly: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("CONST_EVAL_REAL_TABLE_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn const_eval_real_table_controls_pass() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R2=true",
            "a record CONSTANT through the same conv chain (control) \
             must evaluate correctly",
        ),
        (
            "R4=true",
            "the same conv chain at runtime (control) must evaluate \
             correctly",
        ),
        (
            "R5=true",
            "a runtime read of the REAL table through ln (control) must \
             return ln(2)",
        ),
        (
            "R6=true",
            "a function-local INTEGER table at elaboration (control) \
             must evaluate correctly",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "const-eval control row must hold: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}
