//! AOT rotate semantics and wide-operand fallback through VHDL.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    run_fixture_flag(file, top, (!aot).then_some("--no-aot"))
}

fn run_fixture_4state(file: &str, top: &str) -> Output {
    run_fixture_flag(file, top, Some("--aot-4state"))
}

fn run_fixture_flag(file: &str, top: &str, flag: Option<&str>) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_rotate")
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

fn transcript(output: &Output) -> String {
    let (stdout, stderr) = text(output);
    format!("{stdout}{stderr}")
        .lines()
        .filter(|line| {
            !line.starts_with("hdlsim:")
                && !line.starts_with("when:")
                && !line.starts_with("examine:")
                && !line.starts_with("INFO")
                && !line.starts_with("WARN")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn rotates_match_interpreter() {
    let interpreted = run_fixture("rotate.vhd", "rotate_vhd", false);
    let compiled = run_fixture("rotate.vhd", "rotate_vhd", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS rotate")
            && interpreted_out.contains("14 assertion(s) evaluated")
            && !interpreted_out.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS rotate")
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("assertion failed"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "fixture must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn unsigned_wide_rotate_matches_interpreter() {
    let interpreted = run_fixture("wide_rotate.vhd", "wide_rotate_vhd", false);
    let compiled = run_fixture("wide_rotate.vhd", "wide_rotate_vhd", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS wide rotate")
            && interpreted_out.contains("7 assertion(s) evaluated")
            && !interpreted_out.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS wide rotate")
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("assertion failed"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "unsigned wide rotate must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn signed_wide_rotate_matches_interpreter() {
    let interpreted = run_fixture("signed_wide_rotate.vhd", "signed_wide_rotate_vhd", false);
    let compiled = run_fixture("signed_wide_rotate.vhd", "signed_wide_rotate_vhd", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS signed wide rotate")
            && interpreted_out.contains("7 assertion(s) evaluated")
            && !interpreted_out.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS signed wide rotate")
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("assertion failed"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "signed wide rotate must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn too_wide_rotate_matches_interpreter_through_aot() {
    let interpreted = run_fixture("too_wide_rotate.vhd", "too_wide_rotate_vhd", false);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let expected = "PASS too wide rotate fallback";
    assert!(
        interpreted.status.success() && interpreted_out.contains(expected),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    for compiled in [
        run_fixture("too_wide_rotate.vhd", "too_wide_rotate_vhd", true),
        run_fixture_4state("too_wide_rotate.vhd", "too_wide_rotate_vhd"),
    ] {
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && !compiled_out.contains("FAIL"),
            "AOT fixture failed\n{compiled_out}{compiled_err}"
        );
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "proven-known 130-bit rotate must execute through AOT\n{compiled_err}"
        );
        assert_eq!(transcript(&interpreted), transcript(&compiled));
    }
}
