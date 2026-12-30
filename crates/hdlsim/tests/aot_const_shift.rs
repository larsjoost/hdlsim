use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    ("shl_count.v", "shl_count", "PASS shl count"),
    ("shr_count.v", "shr_count", "PASS shr count"),
    ("sar_count.v", "sar_count", "PASS sar count"),
    (
        "sar_mod64_count.v",
        "sar_mod64_count",
        "PASS sar mod64 count",
    ),
    (
        "shl_signed_amount_count.v",
        "shl_signed_amount_count",
        "PASS shl signed amount count",
    ),
    (
        "shl_resize_amount_count.v",
        "shl_resize_amount_count",
        "PASS shl resize amount count",
    ),
    ("shl_index.v", "shl_index", "PASS shl index"),
    (
        "shl_signed_amount_pos.v",
        "shl_signed_amount_pos",
        "PASS shl signed amount pos",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_const_shift")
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
        .join("tests/fixtures/aot_const_shift")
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
fn shift_constant_forms_match_interpreter_through_aot() {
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
fn signed_amount_extension_shapes_use_interpreter_fallback() {
    // a negative constant signed amount sign-extends past 64 on the kernel's
    // signed path, where the runtime path would read it raw
    check_fallback(
        "shl_neg_amount_fallback.v",
        "shl_neg_amount_fallback",
        "PASS shl neg amount fallback",
        "signed shift amount extension",
    );
    // a huge unsigned amount truncates to the left width on the kernel's
    // signed path, where the runtime path would read it raw
    check_fallback(
        "shl_huge_amount_fallback.v",
        "shl_huge_amount_fallback",
        "PASS shl huge amount fallback",
        "signed shift amount extension",
    );
}

#[test]
fn signed_amount_extension_matches_interpreter_through_aot_4state() {
    for (file, top, expected) in [
        (
            "shl_neg_amount_fallback.v",
            "shl_neg_amount_fallback",
            "PASS shl neg amount fallback",
        ),
        (
            "shl_huge_amount_fallback.v",
            "shl_huge_amount_fallback",
            "PASS shl huge amount fallback",
        ),
    ] {
        let interpreted = run_fixture_4state(file, top, false);
        let compiled = run_fixture_4state(file, top, true);
        let (interpreted_out, _) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success() && interpreted_out.contains(expected),
            "interpreter fixture {file} failed\n{interpreted_out}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && !compiled_out.contains("FAIL"),
            "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
        );
        assert_eq!(
            transcript(&interpreted),
            transcript(&compiled),
            "fixture {file}"
        );
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT in 4-state mode\n{compiled_err}"
        );
    }
}
