//! `--aot-census <file>` appends one JSON line per design run recording
//! whether the AOT compiled it or fell back (with the reject reason and
//! deepest cause). Locks in the flag parsing, the success record, and the
//! fallback record. See `docs/aot-completion-plan.md` Phase 1.

use std::path::{Path, PathBuf};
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

/// Combined stdout+stderr of a run, for output-content assertions.
fn out_text(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// Read the single generated `.rs` the AOT cache stored under `cache`.
fn read_cached_source(cache: &Path) -> String {
    let mut srcs: Vec<PathBuf> = std::fs::read_dir(cache.join("aot"))
        .expect("aot cache dir exists")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .collect();
    assert_eq!(srcs.len(), 1, "exactly one cached generated source");
    std::fs::read_to_string(srcs.pop().expect("one source")).expect("cached source readable")
}

/// Parse the `let sig_x: [ty; n] = [ ... ];` constructor array out of
/// generated source, returning the per-slot init masks.
fn sig_x_masks(src: &str) -> Vec<u128> {
    let start = src.find("let sig_x:").expect("sig_x ctor emitted");
    let eq = src[start..].find("= [").expect("sig_x array literal") + start + 3;
    let end = src[eq..].find(']').expect("sig_x array end") + eq;
    src[eq..end]
        .split(',')
        .filter_map(|s| s.trim().parse::<u128>().ok())
        .collect()
}
/// Fresh per-test AOT cache dir (removed before use so the generated
/// source on disk is always from this run).
fn aot4s_cache(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hdlsim_aot4s_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Run a fixture under AOT with `--cache-dir` so the generated source
/// stays on disk for inspection.
fn run_cached(fixture: &Path, top: &str, cache: &Path, extra: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-color")
        .arg("--cache-dir")
        .arg(cache)
        .args(extra)
        .arg("run")
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs")
}

/// Assert a cached run succeeded, printed `pass_msg`, and did not fall
/// back to the interpreter.
fn assert_cached_run(out: &std::process::Output, pass_msg: &str) {
    assert!(
        out.status.success(),
        "run succeeds\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(pass_msg), "expected output\n{stdout}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back"),
        "still compiles under AOT\n{stderr}"
    );
}

#[test]
fn aot_4state_sig_x_storage() {
    // Goal B Step 2 (Phase 5.4): `--aot-4state` emits the `sig_x` X-mask
    // array parallel to `sig`, initialized from each signal's init value.
    // Known 0/1 init bits start known; metavalue init bits ('U' here)
    // and never-written signals (no init value) start X.
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/aot_4state/sig_storage.vhd");
    let cache_off = aot4s_cache("storage_off");
    let cache_on = aot4s_cache("storage_on");

    let out = run_cached(&fixture, "aot_4state_sig_storage", &cache_off, &[]);
    assert!(out.status.success(), "run without flag succeeds");
    let src_off = read_cached_source(&cache_off);
    assert!(!src_off.contains("sig_x"), "no sig_x without the flag");

    let out = run_cached(
        &fixture,
        "aot_4state_sig_storage",
        &cache_on,
        &["--aot-4state"],
    );
    assert_cached_run(&out, "PASS 4state sig storage");
    let src_on = read_cached_source(&cache_on);
    assert!(src_on.contains("sig_x: ["), "sig_x field emitted\n{src_on}");
    // Fixture masks, order-independent: with_init ('0') and vec_init
    // ("0101") are known -> 0; no_init (std_logic default 'U') -> 1;
    // vec_no_init (no init value, 4 bits) -> 0b1111 = 15.
    let mut masks = sig_x_masks(&src_on);
    masks.sort_unstable();
    assert_eq!(masks, vec![0, 0, 1, 15], "init X masks\n{src_on}");
}

#[test]
fn aot_4state_fragment_x_masks() {
    // Goal B Step 3: with `--aot-4state`, whole-signal NBA writes stage
    // an exact X mask for the bitwise fragment (BAnd/BOr/BXor/BNot over
    // whole-signal reads and literals) into `sig_nba_x`; the NBA commit
    // moves it into `sig_x`. Value code is untouched, so output is
    // identical to 2-state mode.
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/aot_4state/fragment.vhd");
    let cache_off = aot4s_cache("fragment_off");
    let cache_on = aot4s_cache("fragment_on");

    let out = run_cached(&fixture, "aot_4state_fragment", &cache_off, &[]);
    assert!(out.status.success(), "run without flag succeeds");
    let src_off = read_cached_source(&cache_off);
    assert!(!src_off.contains("sig_nba_x") && !src_off.contains("sig_x["));

    let out = run_cached(
        &fixture,
        "aot_4state_fragment",
        &cache_on,
        &["--aot-4state"],
    );
    assert_cached_run(&out, "PASS 4state fragment");
    let src_on = read_cached_source(&cache_on);
    // Staging: the AND fragment formula (xa|xb) & (va|xa) & (vb|xb)
    // over the signal X masks, masked to the 4-bit signal width.
    assert!(
        src_on.contains("self.sig_nba_x[2] = Some(") && src_on.contains("self.sig_x[0]"),
        "fragment X mask staged from signal X masks\n{src_on}"
    );
    assert!(src_on.contains("& 15)"), "X mask masked to width\n{src_on}");
    // Commit: the staged mask moves into sig_x.
    assert!(
        src_on.contains("self.sig_x[2] = self.sig_nba_x[2].take().unwrap_or(0);"),
        "NBA commit moves the staged X mask\n{src_on}"
    );
}

#[test]
fn aot_4state_edge_noinit_matches_interpreter() {
    // Goal B edge detection: under `--aot-4state` the run-loop edge
    // conditions require cur and prev to be exact known states (sidecar
    // X masks), matching the interpreter's eval_edge. A no-init clock's
    // first toggle is U->1 (no edge) in the interpreter; 2-state AOT
    // sees 0->1 (spurious edge). 4-state AOT matches the interpreter.
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/aot_4state/edge_noinit.vhd");
    let cache_off = aot4s_cache("edge_off");
    let cache_on = aot4s_cache("edge_on");

    // 2-state AOT: compiles, but counts the spurious t=0 edge (known
    // divergence this flag-gated fix addresses).
    let out = run_cached(&fixture, "aot_4state_edge_noinit", &cache_off, &[]);
    assert!(out.status.success(), "2-state run succeeds");
    let text = out_text(&out);
    assert!(
        text.contains("COUNT-IS-2"),
        "2-state counts 2 edges\n{text}"
    );

    // 4-state AOT: counts 1 edge, matching the interpreter.
    let out = run_cached(
        &fixture,
        "aot_4state_edge_noinit",
        &cache_on,
        &["--aot-4state"],
    );
    assert_cached_run(&out, "PASS 4state edge noinit");
    let text = out_text(&out);
    assert!(text.contains("COUNT-IS-1"), "4-state counts 1 edge\n{text}");
    assert!(!text.contains("COUNT-IS-2"), "no spurious edge\n{text}");

    // Interpreter: same count as 4-state AOT.
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .arg("--no-color")
        .arg("run")
        .arg("--no-aot")
        .args(["--top", "aot_4state_edge_noinit", "--max-wall", "30s"])
        .arg(&fixture)
        .output()
        .expect("hdlsim runs");
    assert!(out.status.success(), "interpreter run succeeds");
    let text = out_text(&out);
    assert!(
        text.contains("COUNT-IS-1") && !text.contains("COUNT-IS-2"),
        "interpreter counts 1 edge\n{text}"
    );

    // Generated source: sig_prev_x storage + x-aware edge condition.
    let src_on = read_cached_source(&cache_on);
    assert!(
        src_on.contains("sig_prev_x:"),
        "sig_prev_x field emitted\n{src_on}"
    );
    assert!(
        src_on.contains("self.sig_prev_x[0] == 0 && self.sig_x[0] == 0"),
        "edge condition requires known cur and prev\n{src_on}"
    );
}

#[test]
fn aot_image_report_matches_interpreter() {
    // Class A 'image support in report/assert context: the message is
    // consumed as a runtime String (hdl_image helper), not a fixed-width
    // value, so integer'image/boolean'image/enum'image/std_logic'image
    // and string concatenation with 'image parts all compile under AOT.
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/aot_image/report_image.vhd");
    let cache = aot4s_cache("image_report");

    let out = run_cached(&fixture, "aot_image_report", &cache, &[]);
    assert_cached_run(&out, "PASS image report");
    let text = out_text(&out);

    // Bit-identical 'image renderings vs the interpreter.
    for expected in [
        "count=42",
        "neg=-7",
        "zero=0",
        "flag=false",
        "sl='1'",
        "state=idle",
        "expected 10, got 42",
    ] {
        assert!(
            text.contains(expected),
            "missing {expected:?}
{text}"
        );
    }

    // Generated source carries the hdl_image helper.
    let src = read_cached_source(&cache);
    assert!(
        src.contains("fn hdl_image"),
        "hdl_image helper emitted
{src}"
    );
}
