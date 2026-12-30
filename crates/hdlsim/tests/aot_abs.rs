use std::path::PathBuf;
use std::process::{Command, Output};

const FALLBACK_CASES: &[(&str, &str, &str, &str)] = &[(
    "abs_lhs_wide_fallback.vhd",
    "abs_lhs_wide_fallback",
    "PASS abs lhs wide fallback",
    "wide abs in lhs",
)];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_abs")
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
fn signed_abs_matches_interpreter_through_aot() {
    let interpreted = run_fixture("abs_signed.vhd", "abs_signed", false);
    let compiled = run_fixture("abs_signed.vhd", "abs_signed", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS abs signed")
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS abs signed")
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "fixture must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn wide_signed_abs_matches_interpreter_through_aot() {
    let interpreted = run_fixture("abs_wide.vhd", "abs_wide", false);
    let compiled = run_fixture("abs_wide.vhd", "abs_wide", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS abs wide")
            && interpreted_out.contains("6 assertion(s) evaluated")
            && !interpreted_out.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS abs wide")
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("assertion failed"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "wide signed abs must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn real_abs_matches_interpreter_through_aot() {
    let interpreted = run_fixture("abs_real.vhd", "abs_real", false);
    let compiled = run_fixture("abs_real.vhd", "abs_real", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS abs real")
            && !interpreted_out.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS abs real")
            && !compiled_out.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "real abs must execute through AOT\n{compiled_out}{compiled_err}"
    );
}

#[test]
fn unsigned_abs_matches_interpreter_through_aot() {
    for (file, top, expected) in [
        ("abs_unsigned.vhd", "abs_unsigned", "PASS abs unsigned"),
        (
            "abs_wide_unsigned.vhd",
            "abs_wide_unsigned",
            "PASS abs wide unsigned",
        ),
        (
            "abs_constant_unsigned.vhd",
            "abs_constant_unsigned",
            "PASS abs constant unsigned",
        ),
    ] {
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
                && !compiled_err.contains("assertion failed"),
            "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
        );
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "unsigned abs must execute through AOT\n{compiled_err}"
        );
    }
}

#[test]
fn proven_abs_forms_match_interpreter_through_aot() {
    for (file, top, expected) in [
        ("abs_constant.vhd", "abs_constant", "PASS abs constant"),
        (
            "abs_constant_nested.vhd",
            "abs_constant_nested",
            "PASS abs constant nested",
        ),
        (
            "abs_lhs_nested.vhd",
            "abs_lhs_nested",
            "PASS abs lhs nested",
        ),
        ("abs_lhs.vhd", "abs_lhs", "PASS abs lhs"),
        (
            "abs_lhs_dynamic_sel.vhd",
            "abs_lhs_dynamic_sel",
            "PASS abs lhs dynamic select",
        ),
    ] {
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
                && !compiled_err.contains("assertion failed"),
            "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
        );
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "proven abs forms must execute through AOT\n{compiled_err}"
        );
    }
}

#[test]
fn unsupported_abs_forms_use_interpreter_fallback() {
    for &(file, top, expected, diagnostic) in FALLBACK_CASES {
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
                && compiled_err.contains(diagnostic)
                && compiled_err.contains("falling back to interpreter")
                && !compiled_err.contains("AOT run"),
            "fixture {file} must use the interpreter\n{compiled_out}{compiled_err}"
        );
    }
}

#[test]
fn wide_abs_lhs_matches_interpreter_through_aot_4state() {
    let file = "abs_lhs_wide_fallback.vhd";
    let top = "abs_lhs_wide_fallback";
    let expected = "PASS abs lhs wide fallback";
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_abs")
        .join(file);
    let run = |aot: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
        command.arg("--no-cache").arg("run");
        if aot {
            command.arg("--aot-4state");
        } else {
            command.arg("--no-aot");
        }
        command
            .args(["--top", top, "--max-wall", "30s"])
            .arg(&fixture)
            .output()
            .expect("hdlsim runs")
    };
    let interpreted = run(false);
    let compiled = run(true);
    let (interpreted_out, _) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && interpreted_out.contains(expected),
        "interpreter fixture failed\n{interpreted_out}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && !compiled_out.contains("FAIL"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "wide abs lhs must execute through AOT in 4-state mode\n{compiled_err}"
    );
}
