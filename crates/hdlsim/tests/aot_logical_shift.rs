use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    (
        "wide_logical_shift.v",
        "wide_logical_shift",
        "PASS wide logical shift",
    ),
    (
        "logical_shift_amount.v",
        "logical_shift_amount",
        "PASS logical shift amount",
    ),
    (
        "signed_logical_amount.v",
        "signed_logical_amount",
        "PASS signed logical amount",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_logical_shift")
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

#[test]
fn logical_shifts_match_interpreter_through_aot() {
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
fn too_wide_logical_shift_uses_interpreter_fallback() {
    let interpreted = run_fixture("too_wide_logical_shift.v", "too_wide_logical_shift", false);
    let compiled = run_fixture("too_wide_logical_shift.v", "too_wide_logical_shift", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    let expected = "PASS too wide logical shift fallback";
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
            && compiled_err.contains("expression width 130 (>128)")
            && compiled_err.contains("falling back to interpreter")
            && !compiled_err.contains("AOT run"),
        "130-bit logical shift must use the interpreter\n{compiled_out}{compiled_err}"
    );
}
