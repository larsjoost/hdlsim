//! Read-only uplevel support: functions that READ enclosing-architecture
//! signals (but never write them) compile under AOT. The shadow slot value
//! is seeded as an extra call argument (`self.sig[enclosing]`), compatible
//! with `&self` function methods. Write uplevel and real-typed uplevel
//! keep their interpreter fallback.

use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str, &str)] = &[(
    "uplevel_read.vhd",
    "aot_uplevel_read_basic",
    "PASS uplevel read basic",
)];

const FALLBACK_CASES: &[(&str, &str, &str, &str)] = &[(
    "uplevel_write_fallback.vhd",
    "aot_uplevel_write_fallback",
    "PASS uplevel write fallback",
    "unsupported signature",
)];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_random")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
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

fn notes(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.find("[note]").map(|i| line[i..].to_string()))
        .collect()
}

#[test]
fn read_only_uplevel_matches_interpreter_through_aot() {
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
            notes(&interpreted),
            notes(&compiled),
            "{file}: notes must match interpreter"
        );
        assert!(
            compiled_err.contains("AOT run") && !compiled_err.contains("falling back"),
            "{file}: must execute through AOT\n{compiled_err}"
        );
    }
}

#[test]
fn write_uplevel_falls_back() {
    for &(file, top, pass, diagnostic) in FALLBACK_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, _) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success() && interpreted_out.contains(pass),
            "interpreter must pass {file}\n{interpreted_out}"
        );
        assert!(
            compiled.status.success() && compiled_out.contains(pass),
            "fallback must still pass {file}\n{compiled_out}{compiled_err}"
        );
        assert!(
            compiled_err.contains(diagnostic) && compiled_err.contains("falling back"),
            "{file}: must fall back with '{diagnostic}'\n{compiled_err}"
        );
    }
}
