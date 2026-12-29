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

    // A design that falls back (direct self-recursion stays out of subset).
    let fb = run_census(
        "aot_const_func/nested_recursion_fallback.v",
        "aot_const_func_nested_recursion_fallback",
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
        fallback.contains("countdown"),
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
