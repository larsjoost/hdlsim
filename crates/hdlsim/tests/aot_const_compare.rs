use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    (
        "cmp_lt_idx_overflow.v",
        "cmp_lt_idx_overflow",
        "PASS cmp lt idx",
    ),
    (
        "cmp_eq_idx_overflow.v",
        "cmp_eq_idx_overflow",
        "PASS cmp eq idx",
    ),
    (
        "cmp_ne_bound_overflow.v",
        "cmp_ne_bound_overflow",
        "PASS cmp ne bound",
    ),
    (
        "cmp_reduction_idx.v",
        "cmp_reduction_idx",
        "PASS cmp reduction idx",
    ),
    (
        "cmp_signed_eq_count.v",
        "cmp_signed_eq_count",
        "PASS cmp signed eq count",
    ),
    (
        "cmp_signed_flag_parent.v",
        "cmp_signed_flag_parent",
        "PASS cmp signed flag parent",
    ),
    (
        "cmp_signed_lt_count.v",
        "cmp_signed_lt_count",
        "PASS cmp signed lt count",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_const_compare")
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
fn compare_constant_forms_match_interpreter_through_aot() {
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

#[test]
fn wide_compare_operands_use_interpreter_fallback() {
    let file = "cmp_wide_operand_count.v";
    let top = "cmp_wide_operand_count";
    let expected = "PASS cmp wide operand count";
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
            && compiled_err.contains("inexact replicate count")
            && compiled_err.contains("falling back to interpreter")
            && !compiled_err.contains("AOT run"),
        "fixture {file} must use the interpreter\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
}
