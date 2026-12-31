//! Differential coverage for continuous assigns with real uplevel reads.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run(fixture: &str, top: &str, aot: bool, four_state: bool) -> Output {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_fallback_location")
        .join(fixture);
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
        .arg(path)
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
    let (stdout, _) = text(output);
    stdout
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
fn concurrent_real_uplevel_read_matches_interpreter_through_aot() {
    for four_state in [false, true] {
        let interpreted = run("assign_loc.vhd", "aot_fallback_loc", false, four_state);
        let compiled = run("assign_loc.vhd", "aot_fallback_loc", true, four_state);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success()
                && interpreted_out.contains("PASS assign location fallback")
                && !interpreted_out.contains("FAIL")
                && !interpreted_err.contains("FAIL"),
            "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains("PASS assign location fallback")
                && !compiled_out.contains("FAIL")
                && !compiled_err.contains("FAIL")
                && compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture must execute through AOT\n{compiled_out}{compiled_err}"
        );
        assert_eq!(transcript(&interpreted), transcript(&compiled));
    }
}
