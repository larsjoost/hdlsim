//! A package body in a file whose stem differs from the unit name must
//! still compile when the spec resolves through the stem index.
//!
//! Unit resolution used to short-circuit on the stem hit: `complex_pkg`
//! resolved from `complex_pkg.vhd` and `complex_pkg_body.vhd` — invisible
//! to a filename index — never compiled. Every subprogram the body
//! defines then ran bodiless, silently returning the return type's
//! default (the W0401 false-positive family: the warning fired for
//! `conv_db`/`conj`/`conv_normalized` even though bodied overloads
//! existed), and once the resolution gap was closed the leftover blind
//! dispatch on formal field-select actuals recursed between the
//! same-arity overloads. This fixture covers both: the body must load
//! (the selective-use call returns the body's computed value) and the
//! record-field formal actual must dispatch to the right overload.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn package_body_in_stem_differing_file_compiles() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    // Only the testbench is named: the spec and the body resolve through
    // the library manager — the layer that dropped the body. `-L` maps a
    // library at the fixtures dir so resolution takes the stem-index path
    // (the defect layer), not the project search.
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_pkgbody",
            "-L",
            &format!("pkgbody_lib={}", dir.display()),
        ])
        .arg(dir.join("vhdl_pkgbody_tb.vhd"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "expected exit 0\n{}{}",
        stdout,
        stderr
    );
    // The body's computed value: scale_of(v, true, 21) = 2 * 21 = 42. A
    // bodiless stub would have returned the integer default (0).
    assert!(
        stdout.contains("r=42"),
        "the body's computed value must reach the testbench\n{}{}",
        stdout,
        stderr
    );
    assert!(
        !stdout.contains("has no body"),
        "the body defines the subprogram — no bodiless warning\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn record_field_formal_actual_dispatches_to_field_overload() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_selfield",
            "-L",
            &format!("selfield_lib={}", dir.display()),
        ])
        .arg(dir.join("vhdl_selfield_tb.vhd"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "expected exit 0\n{}{}",
        stdout,
        stderr
    );
    // wrap(v) -> f(v.a) -> the vector overload counts '1' bits: x"0F" has 4.
    // The record overload (re-entered on a lost field mark) recursed until
    // the call-depth guard stopped the run.
    assert!(
        stdout.contains("n=4"),
        "the field select must bind the vector overload\n{}{}",
        stdout,
        stderr
    );
    assert!(
        !stdout.contains("call depth exceeded"),
        "no recursion between the same-arity overloads\n{}{}",
        stdout,
        stderr
    );
}
