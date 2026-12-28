//! AOT read-write memory regression coverage: array-typed signals lower
//! to flat `self.sig[sid]` storage where element `k` (MSB-first) sits at
//! bit offset `(depth - 1 - k) * elem_width`. Element reads, element
//! writes (constant and dynamic index, blocking and NBA), and whole-memory
//! reads/writes must all execute through AOT instead of falling back to
//! the interpreter.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_mem")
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
fn rw_mem_element_and_flat_access_execute_through_aot() {
    let interpreted = run_fixture("rw_mem.vhd", "aot_rw_mem", false);
    let compiled = run_fixture("rw_mem.vhd", "aot_rw_mem", true);
    assert_passing(&interpreted, "PASS rw mem");
    assert_passing(&compiled, "PASS rw mem");
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "rw memory access must execute through AOT\n{stderr}"
    );
}

#[test]
fn rw_mem_dynamic_index_write_executes_through_aot() {
    let interpreted = run_fixture("rw_mem_dynamic.vhd", "aot_rw_mem_dynamic", false);
    let compiled = run_fixture("rw_mem_dynamic.vhd", "aot_rw_mem_dynamic", true);
    assert_passing(&interpreted, "PASS rw mem dynamic");
    assert_passing(&compiled, "PASS rw mem dynamic");
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "rw memory dynamic index write must execute through AOT\n{stderr}"
    );
}
