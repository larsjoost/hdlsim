//! AOT fallback reasons name where the unsupported construct sits: a
//! `file:line:col` locus appended to the reason, from the concurrent
//! assignment's source location or the innermost failing process statement.

use std::path::PathBuf;
use std::process::Command;

fn run(fixture: &str, top: &str) -> (String, String, bool) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_fallback_location")
        .join(fixture);
    let output = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .arg("--no-color")
        .arg("run")
        .arg("--aot")
        .args(["--top", top, "--max-wall", "30s"])
        .arg(path)
        .output()
        .expect("hdlsim runs");
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.success(),
    )
}

#[test]
fn concurrent_assign_fallback_reason_carries_file_line() {
    let (stdout, stderr, ok) = run("assign_loc.vhd", "aot_fallback_loc");
    assert!(
        ok && stdout.contains("PASS assign location fallback"),
        "fixture must pass through the interpreter fallback\n{stdout}{stderr}"
    );
    assert!(
        stderr.contains("AOT not supported: unsupported expr: function 'scaled' (at ")
            && stderr.contains("assign_loc.vhd:14:5)"),
        "fallback reason must carry the assign's file:line:col\n{stderr}"
    );
}
