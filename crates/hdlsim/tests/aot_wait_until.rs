use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_wait_until")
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

const AOT_CASES: &[(&str, &str, &str)] = &[
    ("wait_recheck.v", "wait_recheck", "PASS wait recheck"),
    ("wait_repeat.v", "wait_repeat", "PASS wait repeat"),
    (
        "wait_timeout.vhd",
        "wait_timeout",
        "1 assertion(s) evaluated",
    ),
    ("wait_stale.vhd", "wait_stale", "2 assertion(s) evaluated"),
    (
        "wait_timeout_only.vhd",
        "wait_timeout_only",
        "1 assertion(s) evaluated",
    ),
    (
        "wait_pure_edge.vhd",
        "wait_pure_edge",
        "2 assertion(s) evaluated",
    ),
];

#[test]
fn wait_until_forms_execute_through_aot() {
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
fn nested_wait_until_executes_through_aot() {
    let interpreted = run_fixture("wait_nested.v", "wait_nested", false);
    let compiled = run_fixture("wait_nested.v", "wait_nested", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && interpreted_out.contains("PASS nested wait until"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success() && compiled_out.contains("PASS nested wait until"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "nested wait until must execute through AOT\n{compiled_err}"
    );
}
