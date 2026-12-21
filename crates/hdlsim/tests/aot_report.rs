use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_report")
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
fn literal_reports_execute_through_aot() {
    let interpreted = run_fixture("report_levels.vhd", "report_levels", false);
    let compiled = run_fixture("report_levels.vhd", "report_levels", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && compiled.status.success(),
        "report levels failed\n{interpreted_out}{interpreted_err}{compiled_out}{compiled_err}"
    );
    for msg in [
        "note message",
        "default message",
        "warning message",
        "error message",
    ] {
        assert!(interpreted_out.contains(msg), "interpreter missing {msg}");
        assert!(compiled_out.contains(msg), "AOT missing {msg}");
    }
    for line in [
        "[note] note message",
        "[note] default message",
        "[warning] warning message",
        "[error] error message",
    ] {
        assert!(compiled_out.contains(line), "AOT missing {line}");
    }
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "reports must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn failure_report_matches_exit_and_stops() {
    let interpreted = run_fixture("report_failure.vhd", "report_failure", false);
    let compiled = run_fixture("report_failure.vhd", "report_failure", true);
    let (interpreted_out, _) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert_eq!(interpreted.status.code(), Some(1));
    assert_eq!(compiled.status.code(), Some(1));
    for output in [&interpreted_out, &compiled_out] {
        assert!(output.contains("failure message"), "{output}");
        assert!(!output.contains("unreachable"), "{output}");
    }
    assert!(compiled_out.contains("[failure] failure message"));
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "failure report must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn dynamic_message_uses_interpreter_fallback() {
    let compiled = run_fixture("report_dynamic_msg.vhd", "report_dynamic_msg", true);
    let (stdout, stderr) = text(&compiled);
    assert!(
        compiled.status.success() && stdout.contains("dynamic"),
        "fallback fixture failed\n{stdout}{stderr}"
    );
    assert!(
        stderr.contains("dynamic report message") && stderr.contains("falling back to interpreter"),
        "dynamic report message must fall back\n{stderr}"
    );
}

#[test]
fn long_literal_messages_execute_through_aot() {
    const REPORT: &str = "this report message is longer than sixteen bytes";
    const ASSERT: &str = "this assertion message is also longer than sixteen bytes";
    let interpreted = run_fixture("report_long.vhd", "report_long", false);
    let compiled = run_fixture("report_long.vhd", "report_long", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    let interpreted_text = format!("{interpreted_out}{interpreted_err}");
    assert!(
        interpreted.status.success()
            && interpreted_text.contains(REPORT)
            && interpreted_text.contains(ASSERT),
        "interpreter fixture failed\n{interpreted_text}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(REPORT)
            && compiled_err.contains(ASSERT)
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "long literals must execute through AOT\n{compiled_out}{compiled_err}"
    );
}
