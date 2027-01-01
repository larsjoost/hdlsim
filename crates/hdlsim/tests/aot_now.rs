use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    ("now_time.v", "now_time", "PASS 10000000"),
    ("now_basic.vhd", "now_basic", "1 assertion(s) evaluated"),
    ("now_timeout.vhd", "now_timeout", "1 assertion(s) evaluated"),
    ("now_wide.vhd", "now_wide", "2 assertion(s) evaluated"),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    run_fixture_flags(file, top, if aot { &[] } else { &["--no-aot"] })
}

fn run_fixture_flags(file: &str, top: &str, flags: &[&str]) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_now")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run").args(flags);
    command
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs")
}

fn run_max_time(file: &str, top: &str, limit: &str, four_state: bool, aot: bool) -> Output {
    let mut flags = vec!["--max-time", limit];
    if !aot {
        flags.push("--no-aot");
    }
    if four_state {
        flags.push("--aot-4state");
    }
    run_fixture_flags(file, top, &flags)
}

fn text(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn current_time_calls_execute_through_aot() {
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
                && !compiled_out.contains("FAIL")
                && !compiled_err.contains("FAIL")
                && !compiled_err.contains("assertion failed"),
            "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
        );
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{compiled_err}"
        );
        if file.ends_with(".v") {
            assert!(compiled_out.contains(expected), "{file}\n{compiled_out}");
        }
    }
}

#[test]
fn realtime_call_executes_through_aot() {
    let interpreted = run_fixture("now_realtime.v", "now_realtime", false);
    let compiled = run_fixture("now_realtime.v", "now_realtime", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("PASS realtime")
            && !interpreted_out.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains("PASS realtime")
            && !compiled_out.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "realtime must execute through AOT\n{compiled_out}{compiled_err}"
    );
}

fn transcript(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| {
            !line.starts_with("hdlsim:")
                && !line.starts_with("when:")
                && !line.starts_with("examine:")
                && !line.starts_with("INFO")
                && !line.starts_with("WARN")
        })
        .map(str::to_string)
        .collect()
}

fn assert_max_time_case(
    file: &str,
    top: &str,
    limit: &str,
    horizon: bool,
    expected: &str,
    four_state: bool,
) {
    let interpreted = run_max_time(file, top, limit, four_state, false);
    let compiled = run_max_time(file, top, limit, four_state, true);
    assert_eq!(interpreted.status.code(), compiled.status.code());
    assert!(compiled.status.success());
    assert_eq!(transcript(&interpreted), transcript(&compiled));
    let (interpreted_out, interpreted_err) = text(&interpreted);
    assert_eq!(
        format!("{interpreted_out}{interpreted_err}").contains("INCOMPLETE"),
        horizon
    );
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        compiled_out.contains(expected),
        "{compiled_out}{compiled_err}"
    );
    assert_eq!(
        format!("{compiled_out}{compiled_err}").contains("INCOMPLETE"),
        horizon
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back"),
        "{compiled_err}"
    );
}

#[test]
fn max_time_matches_interpreter_in_both_modes() {
    for (file, top, limit, horizon, expected) in [
        ("now_time.v", "now_time", "0ns", true, ""),
        ("now_time.v", "now_time", "5ns", true, ""),
        ("now_time.v", "now_time", "10ns", false, "PASS 10000000"),
        ("now_time.v", "now_time", "20ns", false, "PASS 10000000"),
        ("max_time_clock.v", "max_time_clock", "14ns", true, "ten=1"),
        ("max_time_clock.v", "max_time_clock", "15ns", true, "ten=1"),
        (
            "max_time_clock.v",
            "max_time_clock",
            "30ns",
            false,
            "thirty=3",
        ),
        (
            "max_time_clock.v",
            "max_time_clock",
            "35ns",
            false,
            "thirty=3",
        ),
    ] {
        for four_state in [false, true] {
            assert_max_time_case(file, top, limit, horizon, expected, four_state);
        }
    }
}
