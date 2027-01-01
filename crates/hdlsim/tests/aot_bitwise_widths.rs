use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    (
        "bitwise_same_width.v",
        "bitwise_same_width",
        "PASS bitwise same width",
    ),
    (
        "bitwise_or_mixed.v",
        "bitwise_or_mixed",
        "y=f5 and=01 nested=0a",
    ),
    ("bitwise_and_narrow_lit.v", "bitwise_and_narrow_lit", "y=01"),
];

/// Mixed-width bitwise operands read the narrower operand's missing bits as
/// X. Without a literal or isolated-initial constant fold proving a fully
/// known result, two-state codegen keeps the interpreter fallback.
const FALLBACK_CASES: &[(&str, &str)] = &[
    ("bitwise_and_mixed.v", "bitwise_and_mixed"),
    ("bitwise_and_lit_mixed.v", "bitwise_and_lit_mixed"),
    ("bitwise_and_mixed_right.v", "bitwise_and_mixed_right"),
    ("bitwise_inverted_mixed.vhd", "bitwise_inverted_mixed"),
    ("bitwise_xor_mixed.v", "bitwise_xor_mixed"),
    ("bitwise_signals_mixed.v", "bitwise_signals_mixed"),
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
        .join("tests/fixtures/aot_bitwise_widths")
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
fn known_bitwise_matches_interpreter_through_aot() {
    for &(file, top, expected) in AOT_CASES {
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
                && !compiled_out.contains("FAIL"),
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
fn mixed_width_bitwise_uses_interpreter_fallback() {
    for &(file, top) in FALLBACK_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success() && !interpreted_out.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_err.contains("mixed-width bitwise operand extension")
                && compiled_err.contains("falling back to interpreter")
                && !compiled_err.contains("AOT run"),
            "fixture {file} must use the interpreter\n{compiled_out}{compiled_err}"
        );
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
    }
}

fn assert_4state(file: &str, top: &str) {
    let interpreted = run_fixture_4state(file, top, false);
    let compiled = run_fixture_4state(file, top, true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && !interpreted_out.contains("FAIL"),
        "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL"),
        "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "fixture {file} must execute through AOT in 4-state mode\n{compiled_err}"
    );
}

#[test]
fn bitwise_matches_interpreter_through_aot_4state() {
    for &(file, top, _) in AOT_CASES {
        assert_4state(file, top);
    }
    for &(file, top) in FALLBACK_CASES {
        assert_4state(file, top);
    }
}
