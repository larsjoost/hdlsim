//! [EXPECTED-RED] A static call-graph cycle between package-body
//! functions whose back edge is guarded false on every reachable path
//! is legal VHDL — both designators are declared in the package spec,
//! so they are mutually visible in the body — and involves no dynamic
//! recursion. The AOT funcall subset must admit it.
//!
//! Reference: the interpreter compiles and runs the fixture correctly,
//! and Questa 2021.4_3 (-2008) passes the same fixture:
//!   # ** Note: PASS cycle dead backedge
//!
//! Current wrong output (AOT):
//!   WARN ... AOT capability gap: process 0: unsupported expr: function
//!   'total_cost' (at aot_cycle_dead_backedge.vhd:54:9) — cause:
//!   step_cost: no resolvable callee 'total_cost' (ambiguous or
//!   missing) (at aot_cycle_dead_backedge.vhd:25:13)
//!   WARN ... falling back to interpreter (drop --no-aot)
//!
//! The callee exists and is unambiguous; the capability walk re-enters
//! the in-progress callee check and the recursion guard misattributes
//! the rejection to ambiguity. Intentionally red: this test pins the
//! rule until cycle admission lands (worklist in the PR body).

use std::path::PathBuf;
use std::process::{Command, Output};

const FIXTURE: &str = "aot_cycle_dead_backedge.vhd";
const TOP: &str = "aot_cycle_dead_backedge";
const PASS: &str = "PASS cycle dead backedge";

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
fn statically_cyclic_dead_backedge_call_graph_compiles_with_aot() {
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
            && !stderr.contains("falling back to interpreter")
            && !stderr.contains("falling back to interpreter"),
        "fixture {FIXTURE} must compile and run with AOT, no fallback\n{stdout}{stderr}"
    );
}
