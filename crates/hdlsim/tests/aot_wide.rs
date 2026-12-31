//! AOT wide-signal regression coverage: signals wider than 128 bits
//! (non-const-mem) are stored as chunked `Vec<u64>` in `self.wide` and
//! accessed via `wide_read`/`wide_write` helpers. Constant part-selects,
//! bit-selects, and proven-known whole-vector copies/replication are
//! supported; everything else falls back to the interpreter.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_wide")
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

fn filtered_text(output: &Output) -> String {
    text(output)
        .lines()
        .filter(|line| {
            !line.starts_with("hdlsim:")
                && !line.starts_with("when:")
                && !line.starts_with("examine:")
                && !line.starts_with("INFO")
                && !line.starts_with("WARN")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_passing(output: &Output, expected: &str) {
    let text = text(output);
    assert!(
        output.status.success() && text.contains(expected) && !text.contains("FAIL"),
        "fixture failed\n{text}"
    );
}

#[test]
fn wide_proc_var_part_selects_execute_through_aot() {
    let interpreted = run_fixture("wide_proc_var.vhd", "aot_wide_proc_var", false);
    let compiled = run_fixture("wide_proc_var.vhd", "aot_wide_proc_var", true);
    assert_passing(&interpreted, "PASS wide proc var");
    assert_passing(&compiled, "PASS wide proc var");
    assert!(text(&interpreted).contains("11 assertion(s) evaluated"));
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "wide proc var part-selects must execute through AOT\n{stderr}"
    );
}

#[test]
fn wide_cont_assign_part_and_bit_selects_execute_through_aot() {
    let interpreted = run_fixture("wide_cont_assign.vhd", "aot_wide_cont_assign", false);
    let compiled = run_fixture("wide_cont_assign.vhd", "aot_wide_cont_assign", true);
    assert_passing(&interpreted, "PASS wide cont assign");
    assert_passing(&compiled, "PASS wide cont assign");
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "wide cont assign part/bit-selects must execute through AOT\n{stderr}"
    );
}

#[test]
fn wide_cont_assign_cross_chunk_selects_execute_through_aot() {
    let interpreted = run_fixture(
        "wide_cont_assign_concat.vhd",
        "aot_wide_cont_assign_concat",
        false,
    );
    let compiled = run_fixture(
        "wide_cont_assign_concat.vhd",
        "aot_wide_cont_assign_concat",
        true,
    );
    assert_passing(&interpreted, "PASS wide cont assign concat");
    assert_passing(&compiled, "PASS wide cont assign concat");
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "wide cont assign cross-chunk selects must execute through AOT\n{stderr}"
    );
}

#[test]
fn wide_cont_assign_whole_signal_executes_through_aot() {
    let interpreted = run_fixture(
        "wide_cont_assign_fallback.vhd",
        "aot_wide_cont_assign_fallback",
        false,
    );
    let compiled = run_fixture(
        "wide_cont_assign_fallback.vhd",
        "aot_wide_cont_assign_fallback",
        true,
    );
    assert_passing(&interpreted, "PASS wide cont assign fallback");
    assert_passing(&compiled, "PASS wide cont assign fallback");
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "proven whole-signal wide cont assign must execute through AOT\n{stderr}"
    );
    assert_eq!(filtered_text(&interpreted), filtered_text(&compiled));
}
