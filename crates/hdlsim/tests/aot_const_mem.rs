//! AOT constant-array regression coverage: VHDL array-typed constants
//! lower to `$const_idx` reads over a folded literal (and materialize a
//! hidden `__const_<name>` memory signal). Both must execute through AOT
//! instead of falling back to the interpreter.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_const_mem")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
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

fn assert_passing(output: &Output, expected: &str) {
    let text = text(output);
    assert!(
        output.status.success() && text.contains(expected) && !text.contains("FAIL"),
        "fixture failed\n{text}"
    );
}

#[test]
fn const_array_reads_execute_through_aot() {
    let interpreted = run_fixture("const_array.vhd", "aot_const_mem", false);
    let compiled = run_fixture("const_array.vhd", "aot_const_mem", true);
    assert_passing(&interpreted, "PASS const array");
    assert_passing(&compiled, "PASS const array");
    assert!(text(&interpreted).contains("4 assertion(s) evaluated"));
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "const array reads must execute through AOT\n{stderr}"
    );
}

#[test]
fn large_const_array_no_width_check_failure() {
    let interpreted = run_fixture("const_array_large.vhd", "aot_const_mem_large", false);
    let compiled = run_fixture("const_array_large.vhd", "aot_const_mem_large", true);
    assert_passing(&interpreted, "PASS large const array");
    assert_passing(&compiled, "PASS large const array");
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    let signal_width_error = stderr
        .lines()
        .any(|l| l.contains("signal '") && l.contains("bits (>128)"));
    assert!(
        !signal_width_error,
        "const memory total flat width must not trigger the >128 signal width check\n{stderr}"
    );
}

#[test]
fn hierarchical_const_array_no_width_check_failure() {
    let interpreted = run_fixture("const_array_hier.vhd", "aot_const_mem_hier", false);
    let compiled = run_fixture("const_array_hier.vhd", "aot_const_mem_hier", true);
    assert_passing(&interpreted, "PASS hierarchical const array");
    assert_passing(&compiled, "PASS hierarchical const array");
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    let signal_width_error = stderr
        .lines()
        .any(|l| l.contains("signal '") && l.contains("bits (>128)"));
    assert!(
        !signal_width_error,
        "hierarchical const memory (uut.__const_c_lut) must not trigger the >128 signal width check\n{stderr}"
    );
}

#[test]
fn wide_const_element_part_selects_execute_through_aot() {
    let interpreted = run_fixture("const_wide_elem.vhd", "aot_const_wide_elem", false);
    let compiled = run_fixture("const_wide_elem.vhd", "aot_const_wide_elem", true);
    assert_passing(&interpreted, "PASS wide const elem");
    assert_passing(&compiled, "PASS wide const elem");
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "wide const-memory element part-selects must execute through AOT\n{stderr}"
    );
}

#[test]
fn const_array_assertion_failure_matches_interpreter() {
    let interpreted = run_fixture("const_array_fail.vhd", "aot_const_mem_fail", false);
    let compiled = run_fixture("const_array_fail.vhd", "aot_const_mem_fail", true);
    assert!(!interpreted.status.success(), "interpreted must fail");
    assert!(!compiled.status.success(), "AOT must fail");
    assert!(
        text(&interpreted).contains("FAIL idx 0"),
        "interpreted missing assert message\n{}",
        text(&interpreted)
    );
    assert!(
        text(&compiled).contains("FAIL idx 0"),
        "AOT missing assert message\n{}",
        text(&compiled)
    );
}
