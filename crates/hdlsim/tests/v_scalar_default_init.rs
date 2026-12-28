//! Scalar default initial values (LRM 1076 14.4.2): an un-initialized
//! object takes its subtype's left value — `integer` is integer'LEFT
//! (-2147483648), `boolean` false, `bit` '0', `std_ulogic` 'U', and
//! `real` real'LEFT (-1.0e308 for std.standard's range).
//!
//! scalar_default_init.vhd reports all five initial values in one note at
//! t=0. The expected line is the Questa 2021.4 output for the same design
//! (differential ground truth):
//!
//!   int=-2147483648 bool=false bit='0' su='U' real=-1.000000e+308
//!
//! Regressed (hdlsim defaulted bit/std_ulogic/reals to an X state):
//!   int=-2147483648 bool=false bit='X' su='X' real=x
//! The X real read as 0.0 downstream, so out-of-domain function calls
//! fired at t=0 that the reference simulator never reaches (e.g.
//! ARCTAN(0.0, 0.0) in the sccore math disk models).

use std::path::PathBuf;
use std::process::Command;

fn run_probe() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_scalar_default_init/scalar_default_init.vhd");
    // Run from the workspace root: keeps the parse cache in one place
    // for all fixture tests.
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "scalar_default_init"])
        .arg(&f)
        .current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .output()
        .expect("runs");
    // Report notes land on stdout; diagnostics on stderr.
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn un_initialized_scalars_take_their_subtype_left_value() {
    let (stdout, _stderr) = run_probe();
    let expected = "int=-2147483648 bool=false bit='0' su='U' real=-1.000000e+308";
    assert!(
        stdout.contains(expected),
        "initial values must be the LRM left values\nexpected substring: {expected}\nstdout:\n{stdout}"
    );
}
