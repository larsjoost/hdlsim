use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    (
        "replicate_good_count.v",
        "replicate_good_count",
        "PASS replicate good count",
    ),
    (
        "replicate_divrem_count.v",
        "replicate_divrem_count",
        "PASS replicate divrem count",
    ),
    (
        "replicate_wrapped_count.v",
        "replicate_wrapped_count",
        "PASS replicate wrapped count",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_replicate")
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
fn emittable_replicate_counts_match_interpreter_through_aot() {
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
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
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
    assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
}

#[test]
fn non_emittable_replicate_counts_use_interpreter_fallback() {
    check_fallback(
        "replicate_zero_count.v",
        "replicate_zero_count",
        "PASS replicate zero count",
        "zero replicate count",
    );
    check_fallback(
        "replicate_overflow_count.v",
        "replicate_overflow_count",
        "PASS replicate overflow count",
        "zero replicate count",
    );
    check_fallback(
        "replicate_mixed_width_count.v",
        "replicate_mixed_width_count",
        "PASS replicate mixed width count",
        "inexact replicate count",
    );
}
