//! Function-body syscall support: `report` (and `assert`) in function
//! bodies. Non-failure severities just `println!` and work in `&self`
//! function methods; `failure` severity needs `&mut self` and a bare
//! `return;` that cannot exist in a `-> ty` method, so it stays out of
//! the subset (same restriction as the process level's funcall assert).

use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str, &str)] = &[(
    "report_func.vhd",
    "aot_report_func_basic",
    "PASS report func basic",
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

/// Extract just the `[severity] message` portion of each output line,
/// ignoring the interpreter's `file:line:` prefix (the AOT does not
/// emit source locations for report messages — a pre-existing difference).
fn notes(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.find("[note]").map(|i| line[i..].to_string()))
        .collect()
}

#[test]
fn report_in_function_matches_interpreter_through_aot() {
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
            "{file}: report notes must match interpreter"
        );
        assert!(
            compiled_err.contains("AOT run") && !compiled_err.contains("falling back"),
            "{file}: must execute through AOT\n{compiled_err}"
        );
    }
}
