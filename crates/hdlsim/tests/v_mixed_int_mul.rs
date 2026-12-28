//! A mixed vector × integer `*` returns the VECTOR's own length, not a
//! widened product: the vendor's `*"(vector, integer)` overload computes
//! `conv_integer(l) * r` then `conv_signed(.., l'length)`. The lowerer
//! emitted the raw kernel multiply, whose L+R+1 product is a width the
//! vendor never produced — and under the VHDL keep-high rule for
//! length-mismatched assignments the matched-length target truncated from
//! that phantom width, keeping padding bits: `phase_increment_i * channel`
//! landed 0 (the 261-failure tb_multi_phase_generator regression the fair
//! census exposed after the high-keep fix).
//!
//! mixed_int_mul.vhd mirrors the DUT shape: a signed vector signal times
//! an integer generate parameter, an integer generic constant (folded to a
//! signedness-marked literal), and an integer literal — each stored into a
//! same-length signed signal. Expected lines are the Questa 2021.4 output
//! for the same design:
//!
//!   init = 64
//!   step = 128
//!   lit  = 64
//!
//! Regressed (phantom widened product, keep-high truncation):
//!   init = 0
//!   step = 0
//!   lit  = 0

use std::path::PathBuf;
use std::process::Command;

fn run_probe() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_mixed_int_mul/mixed_int_mul.vhd");
    // Run from the workspace root: keeps the parse cache in one place
    // for all fixture tests.
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "mixed_int_mul"])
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
fn vector_times_generate_parameter_is_value_multiply() {
    let (stdout, _stderr) = run_probe();
    let expected = "init = 64";
    assert!(
        stdout.contains(expected),
        "`inc * channel` (generate parameter) must be the value product at l'length\nexpected substring: {expected}\nstdout:\n{stdout}"
    );
}

#[test]
fn vector_times_generic_constant_is_value_multiply() {
    let (stdout, _stderr) = run_probe();
    let expected = "step = 128";
    assert!(
        stdout.contains(expected),
        "`inc * G_CHANNELS` (generic constant, folded to Signed{{Lit}}) must be the value product\nexpected substring: {expected}\nstdout:\n{stdout}"
    );
}

#[test]
fn vector_times_integer_literal_is_value_multiply() {
    let (stdout, _stderr) = run_probe();
    let expected = "lit  = 64";
    assert!(
        stdout.contains(expected),
        "`inc * 1` (integer literal) must be the value product at l'length\nexpected substring: {expected}\nstdout:\n{stdout}"
    );
}
