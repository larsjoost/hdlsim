//! End-to-end tests for the AOT binary cache: a second run of an unchanged
//! design must hit the cache (no rustc), a semantic edit must miss, and
//! `--no-cache` must bypass the cache entirely.

use std::path::PathBuf;
use std::process::Command;

fn fixture(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_now")
        .join(file)
}

fn temp_cache_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "hdlsim_aot_cache_e2e_{}_{}",
        tag,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn run_aot(
    cache_dir: &std::path::Path,
    file: &std::path::Path,
    top: &str,
) -> (String, String, i32) {
    run_aot_limit(cache_dir, file, top, None)
}

fn run_aot_limit(
    cache_dir: &std::path::Path,
    file: &std::path::Path,
    top: &str,
    limit: Option<&str>,
) -> (String, String, i32) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command
        .arg("run")
        .arg("--top")
        .arg(top)
        .arg("--cache-dir")
        .arg(cache_dir)
        .arg("--max-wall")
        .arg("30s");
    if let Some(limit) = limit {
        command.arg("--max-time").arg(limit);
    }
    let output = command.arg(file).output().expect("hdlsim runs");
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code().unwrap_or(1),
    )
}

#[test]
fn second_run_hits_cache_and_skips_rustc() {
    let dir = temp_cache_dir("hit");
    let file = fixture("now_time.v");

    let (_, err1, code1) = run_aot(&dir, &file, "now_time");
    assert_eq!(code1, 0, "first run failed: {err1}");
    assert!(err1.contains("rustc"), "first run must compile: {err1}");
    assert!(!err1.contains("cache hit"), "first run must miss: {err1}");

    let (out2, err2, code2) = run_aot(&dir, &file, "now_time");
    assert_eq!(code2, 0, "second run failed: {err2}");
    assert!(
        err2.contains("AOT cache hit"),
        "second run must hit: {err2}"
    );
    assert!(!err2.contains("rustc "), "hit must skip rustc: {err2}");
    assert!(out2.contains("PASS"), "cached binary output: {out2}");

    let aot_dir = dir.join("aot");
    let entries: Vec<_> = std::fs::read_dir(&aot_dir)
        .expect("aot cache dir exists")
        .filter_map(|e| e.ok())
        .collect();
    assert!(
        entries
            .iter()
            .any(|e| e.path().extension().is_some_and(|x| x == "rs")),
        "generated source kept for inspection"
    );
    assert!(
        entries
            .iter()
            .any(|e| e.path().extension().is_some_and(|x| x == "bin")),
        "compiled binary cached"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn semantic_edit_invalidates_cache() {
    let dir = temp_cache_dir("inval");
    let work = temp_cache_dir("inval_work");
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("now_time.v");
    std::fs::write(&file, std::fs::read(fixture("now_time.v")).unwrap()).unwrap();

    let (_, err1, code1) = run_aot(&dir, &file, "now_time");
    assert_eq!(code1, 0, "first run failed: {err1}");

    // Semantic edit: change the delay, so the generated code changes.
    let edited = std::fs::read_to_string(&file)
        .unwrap()
        .replace("#10;", "#20;")
        .replace("10000000", "20000000");
    std::fs::write(&file, edited).unwrap();

    let (_, err2, _) = run_aot(&dir, &file, "now_time");
    assert!(
        !err2.contains("AOT cache hit"),
        "edited design must miss: {err2}"
    );
    assert!(
        err2.contains("rustc"),
        "edited design must recompile: {err2}"
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn no_cache_bypasses_cache() {
    let dir = temp_cache_dir("nocache");
    let file = fixture("now_time.v");

    for _ in 0..2 {
        let output = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
            .arg("--no-cache")
            .arg("run")
            .arg("--top")
            .arg("now_time")
            .arg("--cache-dir")
            .arg(&dir)
            .arg("--max-wall")
            .arg("30s")
            .arg(&file)
            .output()
            .expect("hdlsim runs");
        let err = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "run failed: {err}");
        assert!(
            !err.contains("AOT cache hit"),
            "--no-cache must not hit: {err}"
        );
        assert!(err.contains("rustc"), "--no-cache must compile: {err}");
    }
    assert!(
        !dir.join("aot").exists(),
        "--no-cache must not populate the cache"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn max_time_is_part_of_cache_key() {
    let dir = temp_cache_dir("horizon");
    let file = fixture("now_time.v");
    let (out5, err5, code5) = run_aot_limit(&dir, &file, "now_time", Some("5ns"));
    assert_eq!(code5, 0, "{err5}");
    assert!(out5.contains("INCOMPLETE") && !out5.contains("PASS"));
    assert!(err5.contains("rustc") && !err5.contains("cache hit"));

    let (out10, err10, code10) = run_aot_limit(&dir, &file, "now_time", Some("10ns"));
    assert_eq!(code10, 0, "{err10}");
    assert!(out10.contains("PASS 10000000") && !out10.contains("INCOMPLETE"));
    assert!(err10.contains("rustc") && !err10.contains("cache hit"));

    let (out10_cached, err10_cached, code10_cached) =
        run_aot_limit(&dir, &file, "now_time", Some("10ns"));
    assert_eq!(code10_cached, 0, "{err10_cached}");
    assert_eq!(out10_cached, out10);
    assert!(err10_cached.contains("AOT cache hit"));
    let _ = std::fs::remove_dir_all(&dir);
}
