use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &[&str])] = &[
    (
        "basic.v",
        "aot_monitor_basic",
        &["m=0", "m=0", "m=1", "m=2", "PASS monitor basic"],
    ),
    (
        "multi.v",
        "aot_monitor_multi",
        &[
            "a=0 b=0000",
            "a=0 b=0000",
            "a=1 b=0000",
            "a=1 b=0001",
            "PASS monitor multi",
        ],
    ),
    (
        "repeat.v",
        "aot_monitor_repeat",
        &[
            "r=0",
            "r=0",
            "r=1",
            "r=1",
            "r=1",
            "r=2",
            "r=2",
            "PASS monitor repeat",
        ],
    ),
    (
        "continuous.v",
        "aot_monitor_continuous",
        &["x=1", "x=1", "x=2", "x=3", "PASS monitor continuous"],
    ),
    (
        "edge.v",
        "aot_monitor_edge",
        &[
            "mon x=1",
            "edge x=1",
            "mon x=1",
            "mon x=3",
            "PASS monitor edge",
        ],
    ),
    (
        "stateless.v",
        "aot_monitor_stateless",
        &[
            "s=0",
            "s=0",
            "s=1",
            "s=1",
            "s=1",
            "s=2",
            "s=2",
            "PASS monitor stateless",
        ],
    ),
    (
        "expr.v",
        "aot_monitor_expr",
        &["sum=1", "sum=1", "sum=3", "sum=5", "PASS monitor expr"],
    ),
    (
        "call_fallback.v",
        "aot_monitor_call_fallback",
        &["bad=0", "bad=0", "bad=1", "PASS monitor call fallback"],
    ),
    (
        "format.v",
        "aot_monitor_format",
        &[
            "a=255.000000 r=0.000000 e=0e0 g=0",
            "a=255.000000 r=0.000000 e=0e0 g=0",
            "a=254.000000 r=1.250000 e=1.25e0 g=1.25",
            "a=254.000000 r=1.500000 e=1.5e0 g=1.5",
            "PASS monitor format",
        ],
    ),
    (
        "strength.v",
        "aot_monitor_strength",
        &[
            "bit=St1 a=Sta5 n=St0",
            "bit=St1 a=Sta5 n=St0",
            "bit=St1 a=Sta5 n=St1",
            "PASS monitor strength",
        ],
    ),
    (
        "scope.v",
        "aot_monitor_scope",
        &[
            "monitor=aot_monitor_scope.uut value=0",
            "monitor=aot_monitor_scope value=0",
            "monitor=aot_monitor_scope value=1",
            "PASS monitor scope",
        ],
    ),
];

const FALLBACK_CASES: &[(&str, &str, &[&str], &str)] = &[(
    "strength_unknown_fallback.v",
    "aot_monitor_strength_unknown_fallback",
    &[
        "bad=StX",
        "bad=StX",
        "PASS monitor strength unknown fallback",
    ],
    "display strength argument",
)];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_monitor")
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

fn output_lines(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .map(str::to_string)
        .collect()
}

fn assert_fixture(output: &Output, expected: &[&str]) {
    let expected = expected
        .iter()
        .map(|line| (*line).to_string())
        .collect::<Vec<_>>();
    assert!(
        output.status.success() && !text(output).contains("FAIL"),
        "fixture failed\n{}",
        text(output)
    );
    assert_eq!(
        output_lines(output),
        expected,
        "fixture output\n{}",
        text(output)
    );
}

#[test]
fn monitored_arguments_match_interpreter_through_aot() {
    for &(file, top, expected) in AOT_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_fixture(&interpreted, expected);
        assert_fixture(&compiled, expected);
        assert_eq!(
            output_lines(&interpreted),
            output_lines(&compiled),
            "fixture {file}"
        );
        let stderr = String::from_utf8_lossy(&compiled.stderr);
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{stderr}"
        );
    }
}

#[test]
fn unsupported_monitor_forms_use_interpreter_fallback() {
    for &(file, top, expected, diagnostic) in FALLBACK_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_fixture(&interpreted, expected);
        assert_fixture(&compiled, expected);
        assert_eq!(
            output_lines(&interpreted),
            output_lines(&compiled),
            "fixture {file}"
        );
        let stderr = String::from_utf8_lossy(&compiled.stderr);
        assert!(
            stderr.contains(diagnostic)
                && stderr.contains("falling back to interpreter")
                && !stderr.contains("AOT run"),
            "fixture {file} must fall back explicitly\n{stderr}"
        );
    }
}

#[test]
fn monitor_strength_unknown_matches_interpreter_through_aot_4state() {
    let file = "strength_unknown_fallback.v";
    let top = "aot_monitor_strength_unknown_fallback";
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_monitor")
        .join(file);
    let run = |aot: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
        command.arg("--no-cache").arg("run");
        if aot {
            command.arg("--aot-4state");
        } else {
            command.arg("--no-aot");
        }
        command
            .args(["--top", top, "--max-wall", "30s"])
            .arg(&fixture)
            .output()
            .expect("hdlsim runs")
    };
    let interpreted = run(false);
    let compiled = run(true);
    let interpreted_out = String::from_utf8_lossy(&interpreted.stdout);
    let compiled_out = String::from_utf8_lossy(&compiled.stdout);
    let compiled_err = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        interpreted.status.success() && interpreted_out.contains("PASS monitor strength unknown"),
        "interpreter fixture failed\n{interpreted_out}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS monitor strength unknown")
            && !compiled_out.contains("FAIL"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "monitor strength unknown must execute through AOT in 4-state mode\n{compiled_err}"
    );
}
