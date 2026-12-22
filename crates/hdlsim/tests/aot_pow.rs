use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    ("pow_basic.v", "pow_basic", "PASS pow"),
    ("pow_signed.v", "pow_signed", "PASS pow signed"),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_pow")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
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
fn exponentiation_matches_interpreter_through_aot() {
    for &(file, top, expected) in AOT_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success()
                && interpreted_out.contains(expected)
                && !interpreted_out.contains("FAIL")
                && !interpreted_err.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && !compiled_out.contains("FAIL")
                && !compiled_err.contains("FAIL"),
            "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
        );
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{compiled_err}"
        );
    }
}

fn check_fallback(file: &str, top: &str, expected: &str, diagnostic: &str) {
    let interpreted = run_fixture(file, top, false);
    let compiled = run_fixture(file, top, true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && interpreted_out.contains(expected),
        "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && compiled_err.contains(diagnostic)
            && compiled_err.contains("falling back to interpreter")
            && !compiled_err.contains("AOT run"),
        "fixture {file} must use the interpreter\n{compiled_out}{compiled_err}"
    );
}

#[test]
fn wide_exponentiation_uses_interpreter_fallback() {
    check_fallback(
        "pow_wide.v",
        "pow_wide",
        "PASS pow wide fallback",
        "wide pow",
    );
}

#[test]
fn constant_exponentiation_uses_interpreter_fallback() {
    check_fallback(
        "pow_constant.v",
        "pow_constant",
        "PASS pow constant fallback",
        "constant pow",
    );
}
