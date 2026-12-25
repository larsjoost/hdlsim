//! AOT fallback notices go through the `log` facade and carry their origin
//! (level + target module path), so the emitting code is pinpointable.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn fallback_notices_are_logged_with_their_origin() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_log_origin")
        .join("fallback.v");
    let output = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .arg("--no-color")
        .arg("run")
        .arg("--aot")
        .args(["--top", "aot_log_origin_fallback", "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("PASS log origin fallback"),
        "fixture must pass through the interpreter fallback\n{stdout}{stderr}"
    );
    assert!(
        stderr.contains("WARN hdlsim::commands::aot: hdlsim: AOT not supported: "),
        "fallback reason must carry its log origin\n{stderr}"
    );
    assert!(
        stderr.contains("function 'uninit_sel' (at ") && stderr.contains("fallback.v:14:"),
        "fallback reason must carry the call site's file:line:col\n{stderr}"
    );
    assert!(
        stderr.contains(
            "WARN hdlsim::commands::aot: hdlsim: falling back to interpreter (drop --aot)"
        ),
        "fallback notice must carry its log origin\n{stderr}"
    );
}
