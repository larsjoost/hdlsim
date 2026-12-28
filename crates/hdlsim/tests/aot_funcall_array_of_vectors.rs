//! [EXPECTED-RED] A function taking and returning an array of vectors
//! (element slice reads, whole-element writes, an array-typed local) is
//! ordinary deterministic VHDL: the interpreter executes it correctly,
//! so the AOT funcall subset must admit the shape and generate the body
//! rather than rejecting it.
//!
//! Reference: the interpreter compiles and runs the fixture correctly
//! (hdlsim interpreter transcript, `PASS array of vectors func`). No
//! Questa transcript is recorded for this fixture: the Questa installs
//! available here reject every `use ieee...` probe with vcom-1136 on
//! both 2021_4 and 2024.3_3, ieee being the only non-std types the
//! fixture builds on. The slicing semantics exercised are elementary
//! and the interpreter transcript pins them.
//!
//! Current wrong output (AOT):
//!   WARN ... AOT not supported: process 0: unsupported expr: function
//!   'row_from_bits' (at aot_array_of_vectors_func.vhd:45:9) — cause:
//!   row_from_bits: unsupported expression (expression) (at
//!   aot_array_of_vectors_func.vhd:25:13)
//!   WARN ... falling back to interpreter (drop --no-aot)
//!
//! The variable-class signature itself is admitted — the reject lands
//! on the element-indexed write inside the body. A signal-class array
//! formal is rejected even earlier, at the signature gate. Both are
//! facets of the same missing capability. Intentionally red: this test
//! pins the rule until array-of-vectors functions land (worklist in the
//! PR body).

use std::path::PathBuf;
use std::process::{Command, Output};

const FIXTURE: &str = "aot_array_of_vectors_func.vhd";
const TOP: &str = "aot_array_of_vectors_func";
const PASS: &str = "PASS array of vectors func";

fn run(aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_funcall")
        .join(FIXTURE);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
    if !aot {
        command.arg("--no-aot");
    }
    command
        .args(["--top", TOP, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs")
}

#[test]
fn array_of_vectors_function_compiles_and_runs_with_aot() {
    // Interpreter leg: the semantic reference, must already pass.
    let interpreted = run(false);
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&interpreted.stdout),
        String::from_utf8_lossy(&interpreted.stderr)
    );
    assert!(
        interpreted.status.success() && all.contains(PASS),
        "interpreter reference run failed\n{all}"
    );

    // AOT leg: must compile the fixture (no fallback WARN), run the
    // generated code, and produce the same verdict.
    let compiled = run(true);
    let stdout = String::from_utf8_lossy(&compiled.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&compiled.stderr).into_owned();
    assert!(
        compiled.status.success()
            && stdout.contains(PASS)
            && stderr.contains("AOT run")
            && !stderr.contains("AOT not supported")
            && !stderr.contains("falling back to interpreter"),
        "fixture {FIXTURE} must compile and run with AOT, no fallback\n{stdout}{stderr}"
    );
}
