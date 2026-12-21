use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    ("for_delay.v", "for_delay", "PASS for delay"),
    (
        "for_always_delay.v",
        "for_always_delay",
        "PASS for always delay",
    ),
    ("for_wait_until.v", "for_wait_until", "PASS for wait until"),
    (
        "for_nested_delay.v",
        "for_nested_delay",
        "PASS for nested delay",
    ),
    (
        "for_repeat_delay.v",
        "for_repeat_delay",
        "PASS for repeat delay",
    ),
    ("for_multi_wait.v", "for_multi_wait", "PASS for multi wait"),
    (
        "for_wait_until.vhd",
        "for_wait_until_vhd",
        "1 assertion(s) evaluated",
    ),
    (
        "for_stateless_control.v",
        "for_stateless_control",
        "PASS for stateless control",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_for_suspensions")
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
fn for_suspensions_execute_through_aot() {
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
                && !compiled_out.contains("FAIL")
                && !compiled_err.contains("FAIL")
                && !compiled_err.contains("assertion failed"),
            "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
        );
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{compiled_err}"
        );
        if file.ends_with(".v") {
            assert!(compiled_out.contains(expected), "{file}\n{compiled_out}");
        }
    }
}

#[test]
fn suspension_loop_control_falls_back() {
    let interpreted = run_fixture("for_suspension_break.v", "for_suspension_break", false);
    let compiled = run_fixture("for_suspension_break.v", "for_suspension_break", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS for suspension break fallback"),
        "interpreter fallback fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS for suspension break fallback")
            && compiled_err.contains("for body with suspension and loop control")
            && compiled_err.contains("falling back to interpreter")
            && !compiled_err.contains("AOT run"),
        "loop control with suspension must use the interpreter\n{compiled_out}{compiled_err}"
    );
}
