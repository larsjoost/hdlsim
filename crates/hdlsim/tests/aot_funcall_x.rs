//! AOT function-call X-propagation regression coverage (4-state mode).

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let flags: &[&str] = if aot {
        &["--aot-4state"]
    } else {
        &["--no-aot", "--aot-4state"]
    };
    run_fixture_flags(file, top, flags)
}

fn run_fixture_2state(file: &str, top: &str, aot: bool) -> Output {
    let flags: &[&str] = if aot { &[] } else { &["--no-aot"] };
    run_fixture_flags(file, top, flags)
}

fn run_fixture_flags(file: &str, top: &str, flags: &[&str]) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_funcall_x")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command
        .arg("--no-cache")
        .arg("--no-color")
        .arg("run")
        .args(flags);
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

fn transcript(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .map(str::to_string)
        .collect()
}

#[test]
fn simple_op_functions_match_interpreter_through_aot_4state() {
    let interpreted = run_fixture("simple_ops.v", "aot_funcall_x_simple_ops", false);
    let compiled = run_fixture("simple_ops.v", "aot_funcall_x_simple_ops", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS funcall x simple ops")
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS funcall x simple ops")
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "fixture must execute through AOT in 4-state mode\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled));
}

#[test]
fn nested_call_functions_match_interpreter_through_aot_4state() {
    let interpreted = run_fixture("nested_ops.v", "aot_funcall_x_nested_ops", false);
    let compiled = run_fixture("nested_ops.v", "aot_funcall_x_nested_ops", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS funcall x nested ops")
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS funcall x nested ops")
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "fixture must execute through AOT in 4-state mode\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled));
}

#[test]
fn nested_width_calls_keep_2state_interpreter_fallback() {
    let interpreted = run_fixture_2state("nested_ops.v", "aot_funcall_x_nested_ops", false);
    let compiled = run_fixture_2state("nested_ops.v", "aot_funcall_x_nested_ops", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS funcall x nested ops")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS funcall x nested ops")
            && compiled_err.contains("unsupported expr: function 'wrapper'")
            && compiled_err.contains("falling back to interpreter")
            && !compiled_err.contains("AOT run"),
        "fixture must use the 2-state interpreter\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled));
}
