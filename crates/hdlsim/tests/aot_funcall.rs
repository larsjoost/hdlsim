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
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_funcall")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
    if aot {
        command.arg("--aot");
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
                && !compiled_err.contains("AOT not supported"),
            "fixture {file} must compile and run with AOT\n{compiled_out}{compiled_err}"
        );
        let compiled_all = combined(&compiled);
        assert_fired_agreement(file, &compiled_all, fired, "AOT");
    }
}
