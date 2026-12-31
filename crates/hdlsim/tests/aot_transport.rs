//! AOT delayed-assignment scheduling and explicit fallback coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "basic.vhd",
        "aot_transport_basic",
        "PASS transport basic",
        "6 assertion(s) evaluated",
    ),
    (
        "multi_fallback.vhd",
        "aot_transport_multi_fallback",
        "PASS transport multi fallback",
        "2 assertion(s) evaluated",
    ),
    (
        "zero_future.vhd",
        "aot_transport_zero_future",
        "PASS transport zero future",
        "3 assertion(s) evaluated",
    ),
    (
        "stateless.vhd",
        "aot_transport_stateless",
        "PASS transport stateless",
        "1 assertion(s) evaluated",
    ),
    (
        "wait_until.vhd",
        "aot_transport_wait_until",
        "PASS transport wait until",
        "0 assertion(s) evaluated",
    ),
    (
        "inertial_basic.vhd",
        "aot_delayed_inertial_basic",
        "PASS delayed inertial basic",
        "1 assertion(s) evaluated",
    ),
    (
        "inertial.vhd",
        "aot_delayed_inertial",
        "PASS delayed inertial",
        "2 assertion(s) evaluated",
    ),
    (
        "transport_earlier.vhd",
        "aot_delayed_transport_earlier",
        "PASS delayed transport earlier",
        "2 assertion(s) evaluated",
    ),
    (
        "dynamic_basic.vhd",
        "aot_delayed_dynamic_basic",
        "PASS delayed dynamic basic",
        "1 assertion(s) evaluated",
    ),
    (
        "dynamic_transport.vhd",
        "aot_delayed_dynamic_transport",
        "PASS delayed dynamic transport",
        "3 assertion(s) evaluated",
    ),
    (
        "dynamic_inertial.vhd",
        "aot_delayed_dynamic_inertial",
        "PASS delayed dynamic inertial",
        "2 assertion(s) evaluated",
    ),
    (
        "dynamic_stateless.vhd",
        "aot_delayed_dynamic_stateless",
        "PASS delayed dynamic stateless",
        "1 assertion(s) evaluated",
    ),
    (
        "dynamic_wait_until.vhd",
        "aot_delayed_dynamic_wait_until",
        "PASS delayed dynamic wait until",
        "0 assertion(s) evaluated",
    ),
    (
        "lhs_bit.vhd",
        "aot_transport_lhs_bit",
        "PASS transport lhs bit",
        "1 assertion(s) evaluated",
    ),
    (
        "dynamic_bit.vhd",
        "aot_delayed_dynamic_bit",
        "PASS delayed dynamic bit",
        "1 assertion(s) evaluated",
    ),
    (
        "dynamic_slice.vhd",
        "aot_delayed_dynamic_slice",
        "PASS delayed dynamic slice",
        "1 assertion(s) evaluated",
    ),
    (
        "dynamic_zero.vhd",
        "aot_delayed_dynamic_zero",
        "PASS delayed dynamic zero",
        "1 assertion(s) evaluated",
    ),
    (
        "zero_merge.vhd",
        "aot_delayed_zero_merge",
        "PASS delayed zero merge",
        "3 assertion(s) evaluated",
    ),
    (
        "future_merge.vhd",
        "aot_delayed_future_merge",
        "PASS delayed future merge",
        "3 assertion(s) evaluated",
    ),
    (
        "repeat_target.vhd",
        "aot_delayed_repeat_target",
        "PASS delayed repeat target",
        "2 assertion(s) evaluated",
    ),
    (
        "clamp.vhd",
        "aot_delayed_clamp",
        "PASS delayed clamp",
        "3 assertion(s) evaluated",
    ),
    (
        "target_stateless.vhd",
        "aot_delayed_target_stateless",
        "PASS delayed target stateless",
        "2 assertion(s) evaluated",
    ),
    (
        "same_time_reversal.vhd",
        "aot_delayed_same_time_reversal",
        "PASS delayed same time reversal",
        "2 assertion(s) evaluated",
    ),
    (
        "mem_bit.vhd",
        "aot_delayed_mem_bit",
        "PASS delayed mem bit",
        "1 assertion(s) evaluated",
    ),
    (
        "mem_element.vhd",
        "aot_delayed_mem_element",
        "PASS delayed mem element",
        "4 assertion(s) evaluated",
    ),
    (
        "mem_oob_fallback.vhd",
        "aot_delayed_mem_oob_fallback",
        "PASS delayed mem oob fallback",
        "3 assertion(s) evaluated",
    ),
    (
        "mem_whole.vhd",
        "aot_delayed_mem_whole",
        "PASS delayed mem whole",
        "2 assertion(s) evaluated",
    ),
    (
        "mem_whole_dynamic.vhd",
        "aot_delayed_mem_whole_dynamic",
        "PASS delayed mem whole dynamic",
        "6 assertion(s) evaluated",
    ),
    (
        "mem_whole_stateless.vhd",
        "aot_delayed_mem_whole_stateless",
        "PASS delayed mem whole stateless",
        "3 assertion(s) evaluated",
    ),
    (
        "mem_zero.vhd",
        "aot_delayed_mem_zero",
        "PASS delayed mem zero",
        "3 assertion(s) evaluated",
    ),
    (
        "mem_reversal.vhd",
        "aot_delayed_mem_reversal",
        "PASS delayed mem reversal",
        "1 assertion(s) evaluated",
    ),
    (
        "multi_target_fallback.vhd",
        "aot_delayed_multi_target_fallback",
        "PASS delayed multi target fallback",
        "1 assertion(s) evaluated",
    ),
    (
        "mem_sensitive_fallback.vhd",
        "aot_delayed_mem_sensitive_fallback",
        "PASS delayed mem sensitive fallback",
        "1 assertion(s) evaluated",
    ),
    (
        "mem_whole_sensitive_fallback.vhd",
        "aot_delayed_mem_whole_sensitive_fallback",
        "PASS delayed mem whole sensitive fallback",
        "1 assertion(s) evaluated",
    ),
    (
        "mem_wait_fallback.vhd",
        "aot_delayed_mem_wait_fallback",
        "PASS delayed mem wait fallback",
        "1 assertion(s) evaluated",
    ),
    (
        "wide_fallback.vhd",
        "aot_delayed_wide_fallback",
        "PASS delayed wide fallback",
        "1 assertion(s) evaluated",
    ),
    (
        "wide_slice.vhd",
        "aot_delayed_wide_slice",
        "PASS delayed wide slice",
        "4 assertion(s) evaluated",
    ),
    (
        "mem_dynamic_fallback.vhd",
        "aot_delayed_mem_dynamic_fallback",
        "PASS delayed mem dynamic fallback",
        "2 assertion(s) evaluated",
    ),
    (
        "mem_dynamic_restart_fallback.vhd",
        "aot_delayed_mem_restart_fallback",
        "PASS delayed mem restart fallback",
        "2 assertion(s) evaluated",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let flag = (!aot).then_some("--no-aot");
    run_fixture_flag(file, top, flag)
}

fn run_fixture_4state(file: &str, top: &str, aot: bool) -> Output {
    let flag = if aot { "--aot-4state" } else { "--no-aot" };
    run_fixture_flag(file, top, Some(flag))
}

fn run_fixture_flag(file: &str, top: &str, flag: Option<&str>) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_transport")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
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

fn transcript(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| {
            !line.starts_with("hdlsim:")
                && !line.starts_with("when:")
                && !line.starts_with("examine:")
        })
        .map(str::to_string)
        .collect()
}

fn check_aot_case(file: &str, top: &str, expected: &str, assertions: &str) {
    let interpreted = run_fixture(file, top, false);
    let compiled = run_fixture(file, top, true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains(expected)
            && interpreted_out.contains(assertions)
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && !compiled_err.contains("assertion failed"),
        "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "fixture {file} must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn delayed_assignments_execute_through_aot() {
    for &(file, top, expected, assertions) in AOT_CASES {
        check_aot_case(file, top, expected, assertions);
    }
}

#[test]
fn delayed_mem_dynamic_index_matches_interpreter_through_aot_4state() {
    let file = "mem_dynamic_fallback.vhd";
    let top = "aot_delayed_mem_dynamic_fallback";
    let expected = "PASS delayed mem dynamic fallback";
    let interpreted = run_fixture_4state(file, top, false);
    let compiled = run_fixture_4state(file, top, true);
    let (interpreted_out, _) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success() && interpreted_out.contains(expected),
        "interpreter fixture failed\n{interpreted_out}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && !compiled_out.contains("FAIL"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "delayed mem dynamic must execute through AOT in 4-state mode\n{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled));
}

#[test]
fn delayed_mem_restart_index_matches_interpreter_in_both_modes() {
    let file = "mem_dynamic_restart_fallback.vhd";
    let top = "aot_delayed_mem_restart_fallback";
    let expected = "PASS delayed mem restart fallback";
    for four_state in [false, true] {
        let run = |aot| {
            if four_state {
                run_fixture_4state(file, top, aot)
            } else {
                run_fixture(file, top, aot)
            }
        };
        let interpreted = run(false);
        let compiled = run(true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success() && interpreted_out.contains(expected),
            "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "restart index must execute through AOT\n{compiled_out}{compiled_err}"
        );
        assert_eq!(
            transcript(&interpreted),
            transcript(&compiled),
            "four_state={four_state}"
        );
    }
}

#[test]
fn delayed_mem_oob_matches_interpreter_through_aot_4state() {
    let file = "mem_oob_fallback.vhd";
    let top = "aot_delayed_mem_oob_fallback";
    let expected = "PASS delayed mem oob fallback";
    let interpreted = run_fixture_4state(file, top, false);
    let compiled = run_fixture_4state(file, top, true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains(expected)
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "constant OOB memory growth must execute through AOT\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled));
}

#[test]
fn transport_multi_matches_interpreter_through_aot_4state() {
    let file = "multi_fallback.vhd";
    let top = "aot_transport_multi_fallback";
    let expected = "PASS transport multi fallback";
    let interpreted = run_fixture_4state(file, top, false);
    let compiled = run_fixture_4state(file, top, true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains(expected)
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && compiled_out.contains(expected)
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL")
            && compiled_err.contains("AOT run")
            && !compiled_err.contains("falling back to interpreter"),
        "resolved delayed drivers must execute through AOT\n{compiled_out}{compiled_err}"
    );
    assert_eq!(transcript(&interpreted), transcript(&compiled));
}

#[test]
fn delayed_wide_matches_interpreter_through_aot_4state() {
    for (file, top, expected) in [
        (
            "wide_fallback.vhd",
            "aot_delayed_wide_fallback",
            "PASS delayed wide fallback",
        ),
        (
            "wide_slice.vhd",
            "aot_delayed_wide_slice",
            "PASS delayed wide slice",
        ),
    ] {
        let interpreted = run_fixture_4state(file, top, false);
        let compiled = run_fixture_4state(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success()
                && interpreted_out.contains(expected)
                && !interpreted_err.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && !compiled_out.contains("FAIL")
                && !compiled_err.contains("FAIL")
                && compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "wide delayed fixture {file} must execute through AOT\n{compiled_out}{compiled_err}"
        );
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
    }
}
