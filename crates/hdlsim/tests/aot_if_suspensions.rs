use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    (
        "if_else_wait_until.v",
        "if_else_wait_until",
        "PASS if else wait until",
    ),
    (
        "if_else_stateless.v",
        "if_else_stateless",
        "PASS if else stateless",
    ),
    ("nested_delay.v", "nested_delay", "PASS nested delay"),
    ("if_div_delay.v", "if_div_delay", "PASS if div delay"),
    ("if_wait.v", "if_wait", "PASS if wait"),
    (
        "repeat_if_wait_until.v",
        "repeat_if_wait_until",
        "PASS repeat if wait until",
    ),
    (
        "if_wait_until.vhd",
        "if_wait_until_vhd",
        "1 assertion(s) evaluated",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_if_suspensions")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
    if !aot {
        command.arg("--no-aot");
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
fn conditional_suspensions_execute_through_aot() {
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
