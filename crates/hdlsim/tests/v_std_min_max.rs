//! VHDL-2008 std.standard MINIMUM/MAXIMUM (predefined for scalar types).
//!
//! Rule (IEEE 1076-2008 std.standard implicit declarations): for every
//! scalar type T, std.standard implicitly declares MINIMUM/MAXIMUM
//! returning the smaller/larger operand; a user bodied overload with the
//! same signature shadows the builtin (LRM 1076 §11.3 hides only the
//! implicit declaration with the same signature).
//!
//! Defect (fixed by this change): the name resolved nowhere and the call
//! evaluated to X — 0.0 in a real context, x in an integer context. The
//! tb_float_sin spectrum checker read a 0.0 floor from `minimum(...)`,
//! raised the expected tone level to 40 dB and failed two DFT rows that
//! pass in the reference simulator (Questa 2021.4: all rows pass,
//! 0 errors).

use std::path::PathBuf;
use std::process::Command;

fn run_top(top: &str) -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_std_min_max/std_min_max.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", top])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn std_min_max_builtin_rows() {
    let (stdout, stderr) = run_top("std_min_max_probe");
    for row in [
        "R1: -3.021000e+01", // real minimum
        "R2: 1.999000e+01",  // real maximum
        "R3: 3.000000e+00",  // real minimum, literals
        "R4: -5.000000e+00", // real minimum, negative
        "R5: 3",             // integer minimum
        "R6: 9",             // integer maximum
        "R7: -5",            // integer minimum, negative (signed compare)
        "R8: false",         // boolean minimum (positional)
        "R9: true",          // boolean maximum
    ] {
        assert!(
            stdout.contains(row),
            "std.standard {row} must evaluate per the LRM\n{stdout}{stderr}"
        );
    }
    assert!(
        stdout.contains("STD_MIN_MAX_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn std_min_max_user_overload_shadows() {
    let (stdout, stderr) = run_top("std_min_max_shadow_probe");
    for row in [
        "S1: -6.038979e+02", // user maximum(real, real) wins (l * r)
        "S2: -3.021000e+01", // unshadowed minimum stays builtin
    ] {
        assert!(
            stdout.contains(row),
            "user overload shadowing of the builtin must follow LRM 11.3: \
             {row}\n{stdout}{stderr}"
        );
    }
    assert!(
        stdout.contains("SHADOW_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}
