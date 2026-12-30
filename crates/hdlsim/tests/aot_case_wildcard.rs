use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    ("case_wild.v", "aot_case_wild", "PASS case wild"),
    ("case_wild.vhd", "aot_case_wild_vhdl", "PASS case wild vhdl"),
    (
        "case_wild_stateless.v",
        "aot_case_wild_stateless",
        "PASS case wild stateless",
    ),
    (
        "case_width.v",
        "aot_case_width",
        "PASS case width default\nPASS case width same\nPASS case width",
    ),
    (
        "case_width_literal_call.v",
        "aot_case_width_literal_call",
        "PASS case width literal call default\nPASS case width literal call match\nPASS case width literal call",
    ),
    (
        "case_width_call.v",
        "aot_case_width_call",
        "PASS case width call",
    ),
    (
        "case_const_expr_choice.v",
        "aot_case_const_expr_choice",
        "PASS case const expr choice",
    ),
    (
        "case_x_literal_choice.v",
        "aot_case_x_literal_choice",
        "PASS case x literal choice",
    ),
    (
        "case_arith_choice.vhd",
        "aot_case_arith_choice",
        "PASS case arith choice",
    ),
    // Direct self-recursion admitted since PR #565 (call_guard depth counter).
    (
        "case_width_recursive_call.v",
        "aot_case_width_recursive_call",
        "PASS case width recursive call default",
    ),
];

const FALLBACK_CASES: &[(&str, &str, &str)] = &[
    (
        "case_wild_fallback.v",
        "aot_case_wild_fallback",
        "PASS case wild fallback",
    ),
    (
        "case_width_unknown_call_fallback.v",
        "aot_case_width_unknown_call_fallback",
        "PASS case width unknown call fallback default",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_case_wildcard")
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
        .filter(|line| {
            !line.starts_with("hdlsim:")
                && !line.starts_with("when:")
                && !line.starts_with("examine:")
        })
        .map(|line| {
            line.find("[note]")
                .map_or_else(|| line.to_string(), |index| line[index..].to_string())
        })
        .collect()
}

fn check_aot_case(file: &str, top: &str, expected: &str) {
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
            && !compiled_err.contains("FAIL")
            && !compiled_err.contains("assertion failed"),
        "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "fixture {file} must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn literal_wildcard_cases_match_interpreter_through_aot() {
    for &(file, top, expected) in AOT_CASES {
        check_aot_case(file, top, expected);
    }
}

#[test]
fn unsupported_wildcard_choices_use_interpreter_fallback() {
    for &(file, top, expected) in FALLBACK_CASES {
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
                && compiled_err.contains("matching case (case?)")
                && compiled_err.contains("falling back to interpreter")
                && !compiled_err.contains("AOT run"),
            "fixture {file} must use the interpreter\n{compiled_out}{compiled_err}"
        );
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
    }
}

#[test]
fn non_literal_wildcard_choice_match_interpreter_through_aot_4state() {
    let file = "case_wild_fallback.v";
    let top = "aot_case_wild_fallback";
    let expected = "PASS case wild fallback";
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_case_wildcard")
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
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains(expected)
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "fixture must execute through AOT in 4-state mode\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
}

#[test]
fn pass_through_call_selector_match_interpreter_through_aot_4state() {
    let file = "case_width_unknown_call_fallback.v";
    let top = "aot_case_width_unknown_call_fallback";
    let expected = "PASS case width unknown call fallback default";
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_case_wildcard")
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
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains(expected)
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "fixture must execute through AOT in 4-state mode\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
}
