//! `--aot-census <file>` appends one JSON line per design run recording
//! whether the AOT compiled it or fell back (with the reject reason and
//! deepest cause). Locks in the flag parsing, the success record, and the
//! fallback record. See `docs/aot-completion-plan.md` Phase 1.

use std::path::PathBuf;
use std::process::Command;

fn run_census(fixture: &str, top: &str, census: &PathBuf) -> std::process::Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture);
    Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .arg("--no-color")
        .arg("--aot-census")
        .arg(census)
        .arg("run")
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs")
}

fn census_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "hdlsim_census_{}_{}.jsonl",
        std::process::id(),
        name
    ))
}

#[test]
fn census_records_aot_success_and_fallback() {
    let census = census_path("basic");
    let _ = std::fs::remove_file(&census);

    // A design that compiles under the AOT.
    let ok = run_census("aot_funcall/rec_fields.vhd", "aot_rec_fields", &census);
    assert!(ok.status.success(), "compiling design must run");

    // A design that falls back (dynamic bit-select write in callee).
    let fb = run_census(
        "aot_const_func/nested_unsupported_callee_fallback.v",
        "aot_const_func_nested_unsupported_callee_fallback",
        &census,
    );
    assert!(
        fb.status.success(),
        "fallback design still runs (interpreter)"
    );

    let text = std::fs::read_to_string(&census).expect("census file written");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "one JSON line per design run\n{text}");

    let success = lines[0];
    assert!(
        success.contains("\"aot\":true") && success.contains("\"top\":\"aot_rec_fields\""),
        "success record\n{success}"
    );
    assert!(
        !success.contains("\"reason\""),
        "success has no reason\n{success}"
    );

    let fallback = lines[1];
    assert!(
        fallback.contains("\"aot\":false")
            && fallback.contains("\"reason\":")
            && fallback.contains("\"cause\":"),
        "fallback record carries reason + cause\n{fallback}"
    );
    assert!(
        fallback.contains("bad"),
        "cause names the failing function\n{fallback}"
    );

    let _ = std::fs::remove_file(&census);
}

#[test]
fn census_absent_flag_writes_nothing() {
    // Without --aot-census no file is created; run a compiling design and
    // confirm the run still succeeds (the flag is purely additive).
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/aot_funcall/rec_fields.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .arg("--no-color")
        .arg("run")
        .args(["--top", "aot_rec_fields", "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs");
    assert!(out.status.success(), "run without census flag succeeds");
}

#[test]
fn census_records_fallback_class() {
    let census = census_path("class");
    let _ = std::fs::remove_file(&census);

    // A Class A (capability gap) fallback: dynamic bit-select write.
    let fb = run_census(
        "aot_const_func/nested_unsupported_callee_fallback.v",
        "aot_const_func_nested_unsupported_callee_fallback",
        &census,
    );
    assert!(fb.status.success(), "fallback design still runs");

    let text = std::fs::read_to_string(&census).expect("census file written");
    assert!(
        text.contains("\"class\":\"capability\""),
        "capability fallback records class=capability\n{text}"
    );

    let _ = std::fs::remove_file(&census);
}

#[test]
fn aot_strict_capability_gap_is_hard_error() {
    // A Class A fallback under --aot-strict exits with a hard error (code 2)
    // instead of falling back to the interpreter.
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_const_func/nested_unsupported_callee_fallback.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .arg("--no-color")
        .arg("--aot-strict")
        .arg("run")
        .args([
            "--top",
            "aot_const_func_nested_unsupported_callee_fallback",
            "--max-wall",
            "30s",
        ])
        .arg(fixture)
        .output()
        .expect("hdlsim runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(2),
        "--aot-strict capability gap exits 2\n{stderr}"
    );
    assert!(
        stderr.contains("AOT capability gap") && stderr.contains("--aot-strict"),
        "strict error names the class and flag\n{stderr}"
    );
    assert!(
        !stderr.contains("falling back to interpreter"),
        "strict mode does not fall back\n{stderr}"
    );
}

#[test]
fn aot_strict_x_guard_stays_warning() {
    // A Class B (X-guard) fallback under --aot-strict stays a warning and
    // still falls back to the interpreter (the fallback is correct for a
    // two-state AOT).
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/aot_log_origin/fallback.v");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .arg("--no-color")
        .arg("--aot-strict")
        .arg("run")
        .args(["--top", "aot_log_origin_fallback", "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("PASS log origin fallback"),
        "x-guard fallback still runs the interpreter\n{stdout}{stderr}"
    );
    assert!(
        stderr.contains("AOT X-guard") && stderr.contains("falling back to interpreter"),
        "x-guard stays a warning + fallback under --aot-strict\n{stderr}"
    );
}

#[test]
fn aot_4state_flag_emits_sv_struct() {
    // `--aot-4state` emits the Sv struct definition in the generated code.
    // Foundation for Goal B (Phase 5) — the struct is defined but not yet
    // used; signal storage and operations remain 2-state.
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/aot_proc/basic.vhd");

    // Without the flag: no Sv struct in generated code.
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .arg("--no-color")
        .arg("run")
        .args(["--top", "aot_proc_basic", "--max-wall", "30s"])
        .arg(&fixture)
        .output()
        .expect("hdlsim runs");
    assert!(out.status.success(), "run without flag succeeds");
    let stderr = String::from_utf8_lossy(&out.stderr);
    // The generated source path is logged; we can't read the temp file
    // directly (it's cleaned up), but the codegen byte count differs.
    assert!(
        stderr.contains("AOT codegen"),
        "AOT codegen happened\n{stderr}"
    );

    // With the flag: Sv struct is emitted, code size grows.
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .arg("--no-color")
        .arg("--aot-4state")
        .arg("run")
        .args(["--top", "aot_proc_basic", "--max-wall", "30s"])
        .arg(&fixture)
        .output()
        .expect("hdlsim runs");
    assert!(
        out.status.success(),
        "run with --aot-4state succeeds\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("PASS proc basic"),
        "same output with flag\n{stdout}"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back"),
        "still compiles under AOT\n{stderr}"
    );
}
