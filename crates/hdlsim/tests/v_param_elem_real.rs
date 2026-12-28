//! An array-of-real subprogram formal must deliver its elements on
//! element reads.
//!
//! Rule (IEEE 1076-1993/2008 subprogram parameter semantics): when a
//! signal is passed as a subprogram actual, the formal is a view of the
//! actual's value; an element read of the formal (directly or after a
//! whole-array copy into a local variable) returns the corresponding
//! element of the actual's current value. In particular the read never
//! returns raw memory contents.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all 6 rows passing, 0 errors):
//! - R1: with a real-array SIGNAL actual updated after initialization,
//!   the formal's element reads inside the subprogram return
//!   undereferenced memory (pointer-sized garbage) instead of the
//!   actual's element values.
//! - R2: a whole-array copy of the formal into a local variable
//!   propagates the same garbage — the workaround does not recover.
//! - Controls R3/R4 (direct signal element reads, concurrent and
//!   process), R5 (constant actual), R6 (integer-array formal) pass —
//!   the defect is specific to element reads through a real-array
//!   formal bound to an updated signal.
//!
//! Census context: tb_float_taylor_series computes its expected value
//! with `expected_q_i <= get_taylor_series(x, f)` where f is a
//! real-array signal; after the first stimulus update hdlsim evaluates
//! the function over undereferenced memory (expected 5.7e20 where the
//! true value is -320), so all 21 data checks report against a
//! corrupted expected while the DUT's own output is correct.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_param_elem_real/param_elem_real.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "param_elem_real_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn param_elem_real_reads_back() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R1: -2.700000e+01",
            "an array-of-real formal must deliver its elements on element \
             reads when the actual is an updated signal",
        ),
        (
            "R2: -2.700000e+01",
            "a whole-array copy of the formal into a local variable must \
             deliver real element values, not the same garbage",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "element reads through an array-of-real formal must return \
             the actual's values: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("PARAM_ELEM_REAL_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn param_elem_real_controls_pass() {
    let (stdout, stderr) = run_tb();
    for row in [
        "R3: -1.000000e+01",
        "R4: -1.000000e+01",
        "R5: -2.700000e+01",
        "R6: 27",
    ] {
        assert!(
            stdout.contains(row),
            "control row {row} must pass\n{stdout}{stderr}"
        );
    }
}
