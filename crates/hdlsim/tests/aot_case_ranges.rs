use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_case_ranges")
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

fn run_fixture_4state(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_case_ranges")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
    if aot {
        command.arg("--aot-4state");
    } else {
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

fn transcript(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .map(|line| {
            line.find("[note]")
                .map_or_else(|| line.to_string(), |index| line[index..].to_string())
        })
        .collect()
}

#[test]
fn range_only_cases_match_interpreter_through_aot() {
    let interpreted = run_fixture("case_range.vhd", "aot_case_range", false);
    let compiled = run_fixture("case_range.vhd", "aot_case_range", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS case range")
            && interpreted_out.contains("5 assertion(s) evaluated")
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS case range")
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && !compiled_err.contains("assertion failed"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "range case must execute through AOT\n{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled));
}

#[test]
fn mixed_plain_and_range_choices_match_interpreter_through_aot() {
    let interpreted = run_fixture("case_range_mixed.vhd", "aot_case_range_mixed", false);
    let compiled = run_fixture("case_range_mixed.vhd", "aot_case_range_mixed", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS case range mixed")
            && interpreted_out.contains("6 assertion(s) evaluated")
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS case range mixed")
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && !compiled_err.contains("assertion failed")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "mixed range case must execute through AOT\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled));
}

#[test]
fn mixed_metavalue_choices_use_interpreter_fallback() {
    let interpreted = run_fixture(
        "case_range_meta_fallback.vhd",
        "aot_case_range_meta_fallback",
        false,
    );
    let compiled = run_fixture(
        "case_range_meta_fallback.vhd",
        "aot_case_range_meta_fallback",
        true,
    );
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS case range meta fallback")
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS case range meta fallback")
            && !compiled_out.contains("FAIL")
            && compiled_err.contains("non-constant index/count")
            && compiled_err.contains("falling back to interpreter")
            && !compiled_err.contains("AOT run"),
        "mixed metavalue case must use the interpreter\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled));
}

#[test]
fn mixed_metavalue_choices_match_interpreter_through_aot_4state() {
    let interpreted = run_fixture_4state(
        "case_range_meta_fallback.vhd",
        "aot_case_range_meta_fallback",
        false,
    );
    let compiled = run_fixture_4state(
        "case_range_meta_fallback.vhd",
        "aot_case_range_meta_fallback",
        true,
    );
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS case range meta fallback")
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS case range meta fallback")
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "mixed metavalue case must execute through AOT in 4-state mode\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled));
}
