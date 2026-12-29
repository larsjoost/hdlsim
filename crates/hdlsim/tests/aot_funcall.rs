//! AOT user-function-call regression coverage: function bodies beyond the
//! integer-slot subset run through generated Rust, never the interpreter.

use std::path::PathBuf;
use std::process::{Command, Output};

/// (fixture file, top, pass marker, message text of asserts that
/// legitimately fire in BOTH backends — empty when none may fire; any
/// other fired assert in the AOT run is a spurious runtime failure).
const CASES: &[(&str, &str, &str, &str)] = &[
    ("real_func.vhd", "aot_real_func", "PASS real func", ""),
    (
        "loop_enum_mathreal.vhd",
        "aot_loop_enum_mathreal",
        "PASS loop enum mathreal",
        "negative root in guarded_root",
    ),
    (
        "default_formal.vhd",
        "aot_default_formal",
        "PASS default formal",
        "",
    ),
    ("rec_fields.vhd", "aot_rec_fields", "PASS rec fields", ""),
    (
        "cross_unit_gain.vhd",
        "aot_cross_unit_gain",
        "PASS cross unit gain",
        "",
    ),
    (
        "dyn_local_default.vhd",
        "aot_dyn_local_default",
        "PASS dyn local default",
        "",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_funcall")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
    if !aot {
        command.arg("--no-aot");
    }
    command
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs")
}

fn combined(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn text(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The fired-assert rule: a fired assert shows up as an "assertion
/// failed" transcript line in the interpreter and an eprintln in the AOT
/// run; a case with no expected fired asserts must not produce one in
/// either backend.
fn assert_fired_agreement(file: &str, all: &str, fired: &str, context: &str) {
    if fired.is_empty() {
        assert!(
            !all.contains("assertion failed"),
            "{context} fixture {file} fired an unexpected assert\n{all}"
        );
    } else {
        assert!(
            all.contains("assertion failed") && all.contains(fired),
            "{context} fixture {file} did not fire the expected assert\n{all}"
        );
    }
}

#[test]
fn real_typed_functions_compile_and_run_with_aot() {
    for &(file, top, expected, fired) in CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, _) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        let interpreted_all = combined(&interpreted);
        assert!(
            interpreted.status.success()
                && interpreted_out.contains(expected)
                && !interpreted_out.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_all}"
        );
        assert_fired_agreement(file, &interpreted_all, fired, "interpreter");
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && !compiled_out.contains("FAIL")
                && compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture {file} must compile and run with AOT\n{compiled_out}{compiled_err}"
        );
        let compiled_all = combined(&compiled);
        assert_fired_agreement(file, &compiled_all, fired, "AOT");
    }
}

/// The dynamic-width negative: a call binding the width-referencing
/// formal with a non-default value must fall back to the interpreter
/// (which re-folds the local's width per call), not miscompile against
/// the declared-default static frame.
#[test]
fn dyn_local_non_default_call_falls_back_to_interpreter() {
    let interpreted = run_fixture(
        "dyn_local_mismatch_fallback.vhd",
        "aot_dyn_local_mismatch",
        false,
    );
    let compiled = run_fixture(
        "dyn_local_mismatch_fallback.vhd",
        "aot_dyn_local_mismatch",
        true,
    );
    let (interpreted_out, _) = text(&interpreted);
    let interpreted_all = combined(&interpreted);
    assert!(
        interpreted.status.success() && interpreted_out.contains("PASS dyn local mismatch"),
        "interpreter must run the mismatch design\n{interpreted_all}"
    );
    let (_, compiled_err) = text(&compiled);
    assert!(
        compiled.status.success()
            && compiled_err.contains("AOT capability gap")
            && compiled_err.contains("edge_marks"),
        "non-default width call must fall back naming the function\n{compiled_err}"
    );
}
