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
    (
        "too_wide_logical_shift.v",
        "too_wide_logical_shift",
        "PASS too wide logical shift fallback",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    run_fixture_flag(file, top, (!aot).then_some("--no-aot"))
}

fn run_fixture_4state(file: &str, top: &str) -> Output {
    run_fixture_flag(file, top, Some("--aot-4state"))
}

fn run_fixture_flag(file: &str, top: &str, flag: Option<&str>) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_logical_shift")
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
fn logical_shifts_match_interpreter_through_aot() {
    for &(file, top, expected) in AOT_CASES {
        let interpreted = run_fixture(file, top, false);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        assert!(
            interpreted.status.success()
                && interpreted_out.contains(expected)
                && !interpreted_out.contains("FAIL")
                && !interpreted_err.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
        );
        for compiled in [run_fixture(file, top, true), run_fixture_4state(file, top)] {
            let (compiled_out, compiled_err) = text(&compiled);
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
            assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        }
    }
}
