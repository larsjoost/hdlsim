//! AOT runtime signal-attribute regression coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "length.vhd",
        "aot_attr_length",
        "PASS runtime attr length",
        "2 assertion(s) evaluated",
    ),
    (
        "bounds.vhd",
        "aot_attr_bounds",
        "PASS runtime attr bounds",
        "4 assertion(s) evaluated",
    ),
];

const FALLBACK_CASES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "direction_fallback.vhd",
        "aot_attr_direction_fallback",
        "PASS runtime attr direction fallback",
        "1 assertion(s) evaluated",
        "signal attribute 'left'",
    ),
    (
        "nonzero_fallback.vhd",
        "aot_attr_nonzero_fallback",
        "PASS runtime attr nonzero fallback",
        "1 assertion(s) evaluated",
        "signal bound attribute on unproven vector",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_signal_attrs")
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

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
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

fn assert_passing(output: &Output, expected: &str) {
    let text = text(output);
    assert!(
        output.status.success() && text.contains(expected) && !text.contains("FAIL"),
        "fixture failed\n{text}"
    );
}

#[test]
fn runtime_vector_attributes_execute_through_aot() {
    for &(file, top, expected, assertions) in PASS_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_passing(&interpreted, expected);
        assert_passing(&compiled, expected);
        assert!(text(&interpreted).contains(assertions), "{file}");
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        let stderr = String::from_utf8_lossy(&compiled.stderr);
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
            "runtime vector attributes must execute through AOT\n{stderr}"
        );
    }
}

#[test]
fn unsupported_runtime_attributes_use_interpreter_fallback() {
    for &(file, top, expected, assertions, diagnostic) in FALLBACK_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_passing(&interpreted, expected);
        assert_passing(&compiled, expected);
        assert!(text(&interpreted).contains(assertions), "{file}");
        assert!(text(&compiled).contains(assertions), "{file}");
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        let stderr = String::from_utf8_lossy(&compiled.stderr);
        assert!(
            stderr.contains(diagnostic)
                && stderr.contains("falling back to interpreter")
                && !stderr.contains("AOT run"),
            "unsupported runtime attributes must fall back explicitly\n{stderr}"
        );
    }
}
