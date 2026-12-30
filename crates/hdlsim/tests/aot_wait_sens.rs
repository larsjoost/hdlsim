use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    (
        "wait_declared.vhd",
        "wait_declared",
        "PASS wait declared sensitivity",
    ),
    (
        "wait_declared.v",
        "wait_declared_v",
        "PASS wait declared verilog",
    ),
    (
        "wait_declared_timeout.vhd",
        "wait_declared_timeout",
        "PASS wait declared timeout",
    ),
    (
        "wait_sens_all.v",
        "wait_sens_all",
        "PASS wait sensitivity all fallback",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let flag = (!aot).then_some("--no-aot");
    run_fixture_flag(file, top, flag)
}

fn run_fixture_4state(file: &str, top: &str, aot: bool) -> Output {
    let flag = if aot { "--aot-4state" } else { "--no-aot" };
    run_fixture_flag(file, top, Some(flag))
}

fn run_fixture_flag(file: &str, top: &str, flag: Option<&str>) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_wait_sens")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
    if let Some(flag) = flag {
        command.arg(flag);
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
fn declared_sensitivity_waits_match_interpreter_through_aot() {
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

#[test]
fn sensitivity_all_wait_matches_interpreter_through_aot_4state() {
    let interpreted = run_fixture_4state("wait_sens_all.v", "wait_sens_all", false);
    let compiled = run_fixture_4state("wait_sens_all.v", "wait_sens_all", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    let expected = "PASS wait sensitivity all fallback";
    assert!(
        interpreted.status.success()
            && interpreted_out.contains(expected)
            && !interpreted_out.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && !compiled_out.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "sensitivity-all wait must execute through AOT\n{compiled_out}{compiled_err}"
    );
    let interpreted_notes = interpreted_out
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .collect::<Vec<_>>();
    let compiled_notes = compiled_out
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .collect::<Vec<_>>();
    assert_eq!(interpreted_notes, compiled_notes);
}
