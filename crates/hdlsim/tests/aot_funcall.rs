//! AOT user-function-call regression coverage: function bodies beyond the
//! integer-slot subset run through generated Rust, never the interpreter.

use std::path::PathBuf;
use std::process::{Command, Output};

const CASES: &[(&str, &str, &str)] = &[("real_func.vhd", "aot_real_func", "PASS real func")];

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

fn text(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn real_typed_functions_compile_and_run_with_aot() {
    for &(file, top, expected) in CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success()
                && interpreted_out.contains(expected)
                && !interpreted_out.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && !compiled_out.contains("FAIL")
                && !compiled_err.contains("assertion failed")
                && compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter")
                && !compiled_err.contains("AOT not supported"),
            "fixture {file} must compile and run with AOT\n{compiled_out}{compiled_err}"
        );
    }
}
