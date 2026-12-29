use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str, &str)] = &[("expr_stmt.v", "aot_expr_stmt", "PASS expr stmt")];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_expr_stmt")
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

fn transcript(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .map(str::to_string)
        .collect()
}

#[test]
fn expr_statements_execute_through_aot() {
    for &(file, top, expected) in PASS_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let interpreted_text = format!(
            "{}{}",
            String::from_utf8_lossy(&interpreted.stdout),
            String::from_utf8_lossy(&interpreted.stderr)
        );
        let compiled_text = format!(
            "{}{}",
            String::from_utf8_lossy(&compiled.stdout),
            String::from_utf8_lossy(&compiled.stderr)
        );
        assert!(
            interpreted.status.success() && interpreted_text.contains(expected),
            "interpreter fixture {file} failed\n{interpreted_text}"
        );
        assert!(
            compiled.status.success() && compiled_text.contains(expected),
            "AOT fixture {file} failed\n{compiled_text}"
        );
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        let stderr = String::from_utf8_lossy(&compiled.stderr);
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{stderr}"
        );
    }
}
