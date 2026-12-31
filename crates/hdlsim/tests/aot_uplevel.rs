//! Uplevel support: functions read and write enclosing-architecture shadows
//! compile under AOT. Every shadow is seeded as an extra call argument;
//! function writes stay in the frame and do not alter flat signal state.

use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str, &str)] = &[
    (
        "uplevel_read.vhd",
        "aot_uplevel_read_basic",
        "PASS uplevel read basic",
    ),
    (
        "uplevel_write_fallback.vhd",
        "aot_uplevel_write_fallback",
        "PASS uplevel write fallback",
    ),
    (
        "uplevel_write_real.vhd",
        "aot_uplevel_write_real",
        "PASS uplevel write real",
    ),
    (
        "uplevel_write_nested.vhd",
        "aot_uplevel_write_nested",
        "PASS uplevel write nested",
    ),
    (
        "uplevel_write_partial.vhd",
        "aot_uplevel_write_partial",
        "PASS uplevel write partial",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    run_fixture_mode(file, top, aot, false)
}

fn run_fixture_4state(file: &str, top: &str, aot: bool) -> Output {
    run_fixture_mode(file, top, aot, true)
}

fn run_fixture_mode(file: &str, top: &str, aot: bool, four_state: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_random")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
    if !aot {
        command.arg("--no-aot");
    }
    if four_state {
        command.arg("--aot-4state");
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
        .map(str::to_string)
        .collect()
}

#[test]
fn uplevel_matches_interpreter_through_aot() {
    for &(file, top, pass) in PASS_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success() && interpreted_out.contains(pass),
            "interpreter must pass {file}\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success() && compiled_out.contains(pass),
            "AOT must pass {file}\n{compiled_out}{compiled_err}"
        );
        assert_eq!(
            transcript(&interpreted),
            transcript(&compiled),
            "{file}: transcript must match interpreter"
        );
        assert!(
            compiled_err.contains("AOT run") && !compiled_err.contains("falling back"),
            "{file}: must execute through AOT\n{compiled_err}"
        );
    }
}

#[test]
fn uplevel_matches_interpreter_through_aot_4state() {
    for &(file, top, pass) in PASS_CASES {
        let interpreted = run_fixture_4state(file, top, false);
        let compiled = run_fixture_4state(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success() && interpreted_out.contains(pass),
            "interpreter must pass {file}\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains(pass)
                && compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back"),
            "{file}: must execute through AOT\n{compiled_out}{compiled_err}"
        );
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
    }
}
