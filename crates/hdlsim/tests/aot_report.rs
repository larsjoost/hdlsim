use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    run_fixture_flag(file, top, (!aot).then_some("--no-aot"))
}

fn run_fixture_4state(file: &str, top: &str, aot: bool) -> Output {
    let flag = if aot { "--aot-4state" } else { "--no-aot" };
    run_fixture_flag(file, top, Some(flag))
}

fn run_fixture_flag(file: &str, top: &str, flag: Option<&str>) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_report")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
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

fn notes(output: &Output) -> Vec<String> {
    let (stdout, _) = text(output);
    stdout
        .lines()
        .filter_map(|line| line.find("[note]").map(|index| line[index..].to_string()))
        .collect()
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
fn dynamic_message_executes_through_aot() {
    let interpreted = run_fixture("report_dynamic_msg.vhd", "report_dynamic_msg", false);
    let compiled = run_fixture("report_dynamic_msg.vhd", "report_dynamic_msg", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && compiled.status.success(),
        "dynamic report failed\n{interpreted_out}{interpreted_err}{compiled_out}{compiled_err}"
    );
    for line in ["[note] dynamic", "[note] abcdefghijklmnop"] {
        assert!(interpreted_out.contains(line), "interpreter missing {line}");
        assert!(compiled_out.contains(line), "AOT missing {line}");
    }
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "dynamic report message must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn dynamic_concat_message_executes_through_aot() {
    let interpreted = run_fixture("report_dynamic_concat.vhd", "report_dynamic_concat", false);
    let compiled = run_fixture("report_dynamic_concat.vhd", "report_dynamic_concat", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && interpreted_out.contains("dynamic!"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success() && compiled_out.contains("[note] dynamic!"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "dynamic concat report message must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn dynamic_assert_message_executes_through_aot() {
    let interpreted = run_fixture("assert_dynamic_msg.vhd", "assert_dynamic_msg", false);
    let compiled = run_fixture("assert_dynamic_msg.vhd", "assert_dynamic_msg", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("dynamic")
            && interpreted_out.contains("2 assertion(s) evaluated"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("[note] dynamic")
            && compiled_out.contains("PASS assert dynamic"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "dynamic assert message must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn resized_literal_assert_message_executes_through_aot() {
    let interpreted = run_fixture("assert_literal_resize.vhd", "assert_literal_resize", false);
    let compiled = run_fixture("assert_literal_resize.vhd", "assert_literal_resize", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && interpreted_out.contains("literal"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("[note] literal")
            && compiled_out.contains("PASS assert literal resize"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "resized literal assert message must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn dynamic_concat_assert_message_executes_through_aot() {
    let interpreted = run_fixture("assert_dynamic_concat.vhd", "assert_dynamic_concat", false);
    let compiled = run_fixture("assert_dynamic_concat.vhd", "assert_dynamic_concat", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    let expected = "PASS assert dynamic concat";
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("dynamic!")
            && interpreted_out.contains(expected),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("[note] dynamic!")
            && compiled_out.contains(expected),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "dynamic concat assert message must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn dynamic_slice_message_executes_through_aot() {
    let interpreted = run_fixture("report_dynamic_slice.vhd", "report_dynamic_slice", false);
    let compiled = run_fixture("report_dynamic_slice.vhd", "report_dynamic_slice", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && interpreted_out.contains("yna"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success() && compiled_out.contains("[note] yna"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "dynamic slice report message must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn dynamic_slice_assert_message_executes_through_aot() {
    let interpreted = run_fixture("assert_dynamic_slice.vhd", "assert_dynamic_slice", false);
    let compiled = run_fixture("assert_dynamic_slice.vhd", "assert_dynamic_slice", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && interpreted_out.contains("yna"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("[note] yna")
            && compiled_out.contains("PASS assert dynamic slice"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "dynamic slice assert message must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn variable_slice_message_executes_through_aot() {
    let interpreted = run_fixture("report_variable_slice.vhd", "report_variable_slice", false);
    let compiled = run_fixture("report_variable_slice.vhd", "report_variable_slice", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && interpreted_out.contains("yna"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("yna")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "variable-width slice must execute through AOT\n{compiled_out}{compiled_err}"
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
            && compiled_out.contains(ASSERT)
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "long literals must execute through AOT\n{compiled_out}{compiled_err}"
    );
}

#[test]
fn dynamic_severity_executes_through_aot() {
    let interpreted = run_fixture(
        "report_dynamic_severity.v",
        "report_dynamic_severity",
        false,
    );
    let compiled = run_fixture("report_dynamic_severity.v", "report_dynamic_severity", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && compiled.status.success(),
        "dynamic severity report failed\n{interpreted_out}{interpreted_err}{compiled_out}{compiled_err}"
    );
    for line in ["[warning] dyn warning", "[note] dyn unknown"] {
        assert!(interpreted_out.contains(line), "interpreter missing {line}");
        assert!(compiled_out.contains(line), "AOT missing {line}");
    }
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "dynamic report severity must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn report_argument_forms_execute_through_aot() {
    let interpreted = run_fixture("report_arg_forms.v", "report_arg_forms", false);
    let compiled = run_fixture("report_arg_forms.v", "report_arg_forms", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && compiled.status.success(),
        "report argument forms failed\n{interpreted_out}{interpreted_err}{compiled_out}{compiled_err}"
    );
    // zero arguments print a bare note; extra arguments are ignored
    assert!(compiled_out.contains("[note]\n"), "AOT missing bare note");
    assert!(
        compiled_out.contains("[note] extra"),
        "AOT missing extra-args report\n{compiled_out}"
    );
    assert!(
        interpreted_out.contains("extra"),
        "interpreter missing extra"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "report argument forms must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn narrow_message_executes_through_aot() {
    let interpreted = run_fixture("report_narrow_message.v", "report_narrow_message", false);
    let compiled = run_fixture("report_narrow_message.v", "report_narrow_message", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && compiled.status.success(),
        "narrow report message failed\n{interpreted_out}{interpreted_err}{compiled_out}{compiled_err}"
    );
    // 20'h4_4241 stringifies to a partial top byte 0x04 then "BA"
    for output in [&interpreted_out, &compiled_out] {
        assert!(
            output.contains("\u{4}BA"),
            "missing narrow message\n{output}"
        );
    }
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "narrow report message must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn dynamic_failure_severity_exits_and_stops() {
    let interpreted = run_fixture("report_dynamic_failure.v", "report_dynamic_failure", false);
    let compiled = run_fixture("report_dynamic_failure.v", "report_dynamic_failure", true);
    let (interpreted_out, _) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert_eq!(interpreted.status.code(), Some(1));
    assert_eq!(compiled.status.code(), Some(1));
    assert!(interpreted_out.contains("boom"), "{interpreted_out}");
    assert!(compiled_out.contains("[failure] boom"), "{compiled_out}");
    assert!(!compiled_out.contains("unreachable"), "{compiled_out}");
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "dynamic failure severity must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn nested_arithmetic_images_execute_through_aot_in_both_modes() {
    let file = "report_nested_arithmetic_image.vhd";
    let top = "report_nested_arithmetic_image";
    let interpreted = run_fixture(file, top, false);
    assert!(interpreted.status.success());
    let interpreted_notes = notes(&interpreted);
    for expected in ["rem=-2", "mod=1", "div=-2"] {
        assert!(interpreted_notes.iter().any(|note| note.contains(expected)));
    }
    for compiled in [
        run_fixture(file, top, true),
        run_fixture_4state(file, top, true),
    ] {
        let (stdout, stderr) = text(&compiled);
        assert!(
            compiled.status.success()
                && stderr.contains("AOT run")
                && !stderr.contains("falling back to interpreter"),
            "nested arithmetic image failed\n{stdout}{stderr}"
        );
        assert_eq!(notes(&compiled), interpreted_notes, "{stdout}{stderr}");
    }
}

#[test]
fn unknown_direct_image_guard_matches_interpreter() {
    let file = "report_unknown_image.vhd";
    let top = "report_unknown_image";
    let interpreted = run_fixture(file, top, false);
    assert!(interpreted.status.success());
    let interpreted_notes = notes(&interpreted);
    let compiled = run_fixture(file, top, true);
    let (stdout, stderr) = text(&compiled);
    assert!(
        compiled.status.success()
            && stderr.contains("dynamic report message")
            && stderr.contains("falling back to interpreter"),
        "unknown default image must fall back\n{stdout}{stderr}"
    );
    assert_eq!(notes(&compiled), interpreted_notes);
    let compiled = run_fixture_4state(file, top, true);
    let (stdout, stderr) = text(&compiled);
    assert!(
        compiled.status.success()
            && stderr.contains("AOT run")
            && !stderr.contains("falling back to interpreter"),
        "known-mask unknown image must execute through 4-state AOT\n{stdout}{stderr}"
    );
    assert_eq!(notes(&compiled), interpreted_notes, "{stdout}{stderr}");
}

#[test]
fn unknown_nested_image_keeps_unproven_fallback() {
    let file = "report_unknown_nested_image.vhd";
    let top = "report_unknown_nested_image";
    let interpreted = run_fixture(file, top, false);
    assert!(interpreted.status.success());
    for compiled in [
        run_fixture(file, top, true),
        run_fixture_4state(file, top, true),
    ] {
        let (stdout, stderr) = text(&compiled);
        assert!(
            compiled.status.success()
                && stderr.contains("dynamic report message")
                && stderr.contains("falling back to interpreter"),
            "unproven nested unknown image must fall back\n{stdout}{stderr}"
        );
        assert_eq!(notes(&compiled), notes(&interpreted), "{stdout}{stderr}");
    }
}

#[test]
fn known_radix_messages_execute_through_aot_in_both_modes() {
    let file = "report_radix_known.vhd";
    let top = "report_radix_known";
    let interpreted = run_fixture(file, top, false);
    assert!(interpreted.status.success());
    let interpreted_notes = notes(&interpreted);
    for expected in [
        "h8=B2",
        "o8=262",
        "h5=15",
        "h9=1AB",
        "rol=CA",
        "ror=AC",
        "h128=0123456789ABCDEF",
        "o128=001106425474",
        "b128=000000010010",
    ] {
        assert!(interpreted_notes.iter().any(|note| note.contains(expected)));
    }
    for compiled in [
        run_fixture(file, top, true),
        run_fixture_4state(file, top, true),
    ] {
        let (stdout, stderr) = text(&compiled);
        assert!(
            compiled.status.success()
                && stderr.contains("AOT run")
                && !stderr.contains("falling back to interpreter"),
            "known radix message failed\n{stdout}{stderr}"
        );
        assert_eq!(notes(&compiled), interpreted_notes, "{stdout}{stderr}");
    }
}

#[test]
fn unknown_radix_messages_use_guarded_modes() {
    let file = "report_radix_unknown.vhd";
    let top = "report_radix_unknown";
    let interpreted = run_fixture(file, top, false);
    assert!(interpreted.status.success());
    let interpreted_notes = notes(&interpreted);
    let compiled = run_fixture(file, top, true);
    let (stdout, stderr) = text(&compiled);
    assert!(
        compiled.status.success()
            && stderr.contains("dynamic report message")
            && stderr.contains("falling back to interpreter"),
        "unknown default radix message must fall back\n{stdout}{stderr}"
    );
    assert_eq!(notes(&compiled), interpreted_notes);
    let compiled = run_fixture_4state(file, top, true);
    let (stdout, stderr) = text(&compiled);
    assert!(
        compiled.status.success()
            && stderr.contains("AOT run")
            && !stderr.contains("falling back to interpreter"),
        "exact-mask radix message must execute through 4-state AOT\n{stdout}{stderr}"
    );
    assert_eq!(notes(&compiled), interpreted_notes, "{stdout}{stderr}");
}

fn assert_radix_fallback(file: &str, top: &str) {
    let interpreted = run_fixture(file, top, false);
    assert!(interpreted.status.success(), "{file}");
    for compiled in [
        run_fixture(file, top, true),
        run_fixture_4state(file, top, true),
    ] {
        let (stdout, stderr) = text(&compiled);
        assert!(
            compiled.status.success()
                && stderr.contains("falling back to interpreter")
                && !stderr.contains("AOT run"),
            "radix negative control {file} must fall back\n{stdout}{stderr}"
        );
        assert_eq!(notes(&compiled), notes(&interpreted), "{file}");
    }
}

#[test]
fn radix_negative_controls_keep_fallback() {
    let file = "report_radix_unknown_rotate.vhd";
    let top = "report_radix_unknown_rotate";
    assert_radix_fallback(file, top);
    let file = "report_radix_comparison_fallback.vhd";
    let top = "report_radix_comparison_fallback";
    assert_radix_fallback(file, top);
    let file = "report_radix_to_string_fallback.vhd";
    let top = "report_radix_to_string_fallback";
    assert_radix_fallback(file, top);
    let file = "report_radix_overload_fallback.vhd";
    let top = "report_radix_overload_fallback";
    assert_radix_fallback(file, top);
}
