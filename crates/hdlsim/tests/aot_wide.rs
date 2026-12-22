//! AOT wide-signal regression coverage: signals wider than 128 bits
//! (non-const-mem) are stored as chunked `Vec<u64>` in `self.wide` and
//! accessed via `wide_read`/`wide_write` helpers. Only constant
//! part-select and bit-select operations are supported; everything else
//! falls back to the interpreter.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_wide")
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
