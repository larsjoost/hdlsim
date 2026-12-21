use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    ("iff_sens.v", "iff_sens", "PASS iff sens"),
    ("iff_wait.v", "iff_wait", "PASS iff wait"),
    ("iff_wide.v", "iff_wide", "PASS iff wide"),
    ("iff_div.v", "iff_div", "PASS iff div"),
];

const FALLBACK_CASES: &[(&str, &str, &str)] = &[
    (
        "iff_unsupported.v",
        "iff_unsupported",
        "PASS iff unsupported fallback",
    ),
    (
        "iff_sens_unsupported.v",
        "iff_sens_unsupported",
        "PASS iff sens unsupported fallback",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_edge_iff")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
    if aot {
        command.arg("--aot");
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
fn qualified_edges_execute_through_aot() {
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
fn unsupported_edge_qualifier_uses_interpreter_fallback() {
    for &(file, top, expected) in FALLBACK_CASES {
        let compiled = run_fixture(file, top, true);
        let (stdout, stderr) = text(&compiled);
        assert!(
            compiled.status.success() && stdout.contains(expected),
            "fallback fixture {file} failed\n{stdout}{stderr}"
        );
        assert!(
            stderr.contains("unsupported expr") && stderr.contains("falling back to interpreter"),
            "unsupported qualifier must fall back\n{stderr}"
        );
        assert!(
            !stderr.contains("AOT run"),
            "unsupported qualifier ran AOT\n{stderr}"
        );
    }
}
