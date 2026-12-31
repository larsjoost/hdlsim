use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

type Image = (&'static str, &'static str);
type ImageCase = (&'static str, &'static str, &'static str, &'static [Image]);
type ErrorCase = (&'static str, &'static str, &'static str, &'static str);
type FallbackCase = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<Image>,
);

const INPUT_FILES: &[(&str, &str)] = &[
    ("read.txt", "12 34 "),
    ("read_binary.txt", "00010010 00110100 "),
    ("directive.txt", "@0\n12 34 "),
    ("range_window.txt", "22 33 "),
    ("sparse.txt", "@1 34 @0 12 "),
    ("binary_directive.txt", "@1 00110100 @0 00010010 "),
    ("window_sparse.txt", "@2 33 @1 22 "),
    ("window_binary.txt", "@2 00110100 @1 00010010 "),
    ("window_oob.txt", "@0 11 @1 22 @2 33 "),
    ("window_short.txt", "@1 34 "),
    ("window_extra.txt", "22 33 44 "),
    ("sparse_partial.txt", "@2 34 "),
    ("binary_partial.txt", "00010010 "),
    ("empty_read.txt", ""),
    ("duplicate.txt", "@0 12 @0 34 "),
    ("oob.txt", "@2 12 "),
    ("bad_directive.txt", "@x 12 34 "),
    ("range_oob.txt", "12 34 56 "),
    ("unknown_read.txt", "xx 34 "),
    ("sign.txt", "+1 34 "),
    ("short.txt", "12 "),
    ("second.txt", "56 78 "),
    ("wide65.txt", "1_0000_0000_0000_0001 "),
    ("wide128.txt", "8000_0000_0000_0000_0000_0000_0000_0001 "),
    ("fit.txt", "20 "),
];

const READ_CASES: &[(&str, &str, &str)] = &[
    ("read.v", "aot_memfile_read", "PASS memfile read"),
    (
        "read_binary.v",
        "aot_memfile_read_binary",
        "PASS memfile read binary",
    ),
    (
        "read_range.v",
        "aot_memfile_read_range",
        "PASS memfile read range",
    ),
    (
        "read_directive.v",
        "aot_memfile_read_directive",
        "PASS memfile read directive",
    ),
    (
        "read_sparse_directive.v",
        "aot_memfile_read_sparse_directive",
        "PASS memfile read sparse directive",
    ),
    (
        "read_binary_directive.v",
        "aot_memfile_read_binary_directive",
        "PASS memfile read binary directive",
    ),
    (
        "read_combined.v",
        "aot_memfile_read_combined",
        "PASS memfile read combined",
    ),
    (
        "read_wide65.v",
        "aot_memfile_read_wide65",
        "PASS memfile read wide65",
    ),
    (
        "read_wide128.v",
        "aot_memfile_read_wide128",
        "PASS memfile read wide128",
    ),
    (
        "read_oob_directive_fallback.v",
        "aot_memfile_read_oob_directive_fallback",
        "PASS memfile read oob directive fallback",
    ),
    (
        "read_window_oob_fallback.v",
        "aot_memfile_read_window_oob_fallback",
        "PASS memfile read window oob fallback",
    ),
    (
        "read_window_bad_directive_fallback.v",
        "aot_memfile_read_window_bad_directive_fallback",
        "PASS memfile read window bad directive fallback",
    ),
    (
        "read_window_extra_fallback.v",
        "aot_memfile_read_window_extra_fallback",
        "PASS memfile read window extra fallback",
    ),
    (
        "read_bad_directive_fallback.v",
        "aot_memfile_read_bad_directive_fallback",
        "PASS memfile read bad directive fallback",
    ),
    (
        "read_range_expr_fallback.v",
        "aot_memfile_read_range_expr_fallback",
        "PASS memfile read range expr fallback",
    ),
    (
        "read_range_oob_fallback.v",
        "aot_memfile_read_range_oob_fallback",
        "PASS memfile read range oob fallback",
    ),
    (
        "read_unknown_fallback.v",
        "aot_memfile_read_unknown_fallback",
        "PASS memfile read unknown fallback",
    ),
    (
        "read_sign_fallback.v",
        "aot_memfile_read_sign_fallback",
        "PASS memfile read sign fallback",
    ),
    (
        "read_fit_fallback.v",
        "aot_memfile_read_fit_fallback",
        "PASS memfile read fit fallback",
    ),
    (
        "read_multidriver_fallback.v",
        "aot_memfile_read_multidriver_fallback",
        "PASS memfile read multidriver fallback",
    ),
    (
        "read_continuous_fallback.v",
        "aot_memfile_read_continuous_fallback",
        "PASS memfile read continuous fallback",
    ),
    (
        "read_repeated_fallback.v",
        "aot_memfile_read_repeated_fallback",
        "PASS memfile read repeated fallback",
    ),
    (
        "read_observer_fallback.v",
        "aot_memfile_read_observer_fallback",
        "PASS memfile read observer fallback",
    ),
];

const READ_4STATE_CASES: &[(&str, &str, &str)] = &[
    (
        "read_range_window_fallback.v",
        "aot_memfile_read_range_window_fallback",
        "PASS memfile read range window fallback",
    ),
    (
        "read_window_sparse_fallback.v",
        "aot_memfile_read_window_sparse_fallback",
        "PASS memfile read window sparse fallback",
    ),
    (
        "read_window_binary_fallback.v",
        "aot_memfile_read_window_binary_fallback",
        "PASS memfile read window binary fallback",
    ),
    (
        "read_short_fallback.v",
        "aot_memfile_read_short_fallback",
        "PASS memfile read short fallback",
    ),
    (
        "read_window_short_fallback.v",
        "aot_memfile_read_window_short_fallback",
        "PASS memfile read window short fallback",
    ),
    (
        "read_sparse_partial_fallback.v",
        "aot_memfile_read_sparse_partial_fallback",
        "PASS memfile read sparse partial fallback",
    ),
    (
        "read_binary_partial_fallback.v",
        "aot_memfile_read_binary_partial_fallback",
        "PASS memfile read binary partial fallback",
    ),
    (
        "read_duplicate_directive_fallback.v",
        "aot_memfile_read_duplicate_directive_fallback",
        "PASS memfile read duplicate directive fallback",
    ),
    (
        "read_window_duplicate_fallback.v",
        "aot_memfile_read_window_duplicate_fallback",
        "PASS memfile read window duplicate fallback",
    ),
    (
        "read_empty_fallback.v",
        "aot_memfile_read_empty_fallback",
        "PASS memfile read empty fallback",
    ),
    (
        "read_observer_fallback.v",
        "aot_memfile_read_observer_fallback",
        "PASS memfile read observer fallback",
    ),
];

type WriteImageCase = (&'static str, &'static str, &'static str, Option<Image>);

const WRITEMEM_4STATE_CASES: &[WriteImageCase] = &[
    (
        "unknown_fallback.v",
        "aot_memfile_unknown_fallback",
        "PASS memfile unknown fallback",
        Some(("unknown.txt", "xx xx ")),
    ),
    (
        "multidriver_fallback.v",
        "aot_memfile_multidriver_fallback",
        "PASS memfile multidriver fallback",
        None,
    ),
    (
        "partial_fallback.v",
        "aot_memfile_partial_fallback",
        "PASS memfile partial fallback",
        Some(("partial.txt", "56 xx ")),
    ),
    (
        "nba_immediate_fallback.v",
        "aot_memfile_nba_immediate_fallback",
        "PASS memfile nba immediate fallback",
        Some(("nba_immediate.txt", "xx xx ")),
    ),
    (
        "loop_fallback.v",
        "aot_memfile_loop_fallback",
        "PASS memfile loop fallback",
        None,
    ),
    (
        "literal_unknown_fallback.v",
        "aot_memfile_literal_unknown_fallback",
        "PASS memfile literal unknown fallback",
        None,
    ),
    (
        "range_unknown_fallback.v",
        "aot_memfile_range_unknown_fallback",
        "PASS memfile range unknown fallback",
        Some(("unknown_range.txt", "12 34 ")),
    ),
    (
        "range_expr_fallback.v",
        "aot_memfile_range_expr_fallback",
        "PASS memfile range expr fallback",
        Some(("expr_range.txt", "12 34 ")),
    ),
    (
        "range_multidriver_fallback.v",
        "aot_memfile_range_multidriver_fallback",
        "PASS memfile range multidriver fallback",
        Some(("multidriver_range.txt", "12 34 ")),
    ),
    (
        "range_cross_fallback.v",
        "aot_memfile_range_cross_fallback",
        "PASS memfile range cross fallback",
        Some(("cross_range.txt", "12 34 ")),
    ),
    (
        "range_control_fallback.v",
        "aot_memfile_range_control_fallback",
        "PASS memfile range control fallback",
        Some(("control_range.txt", "12 34 ")),
    ),
];

const IMAGE_CASES: &[ImageCase] = &[
    (
        "write.v",
        "aot_memfile_write",
        "PASS memfile write",
        &[
            ("full.txt", "00 11 22 33 44 55 66 77 "),
            ("tail.txt", "@5\n55 66 77 "),
            ("binary.txt", "@2\n00100010 00110011 01000100 "),
            ("narrow.txt", "x1 x2 x3 "),
            ("empty.txt", ""),
        ],
    ),
    (
        "rows.v",
        "aot_memfile_rows",
        "PASS memfile rows",
        &[("rows.txt", "0 1 2 3 4 5 6 7 \n@8\n8 9 ")],
    ),
    (
        "range_dynamic.v",
        "aot_memfile_range_dynamic",
        "PASS memfile range dynamic",
        &[("range.txt", "12 34 ")],
    ),
    (
        "range_expr_fallback.v",
        "aot_memfile_range_expr_fallback",
        "PASS memfile range expr fallback",
        &[("expr_range.txt", "12 34 ")],
    ),
    (
        "range_control_fallback.v",
        "aot_memfile_range_control_fallback",
        "PASS memfile range control fallback",
        &[("control_range.txt", "12 34 ")],
    ),
    (
        "range_nba_fallback.v",
        "aot_memfile_range_nba_fallback",
        "PASS memfile range nba fallback",
        &[
            ("nba_range.txt", "12 34 "),
            ("nba_initialized_immediate.txt", "12 "),
            ("nba_initialized_delayed.txt", "12 34 "),
        ],
    ),
    (
        "range_multidriver_fallback.v",
        "aot_memfile_range_multidriver_fallback",
        "PASS memfile range multidriver fallback",
        &[("multidriver_range.txt", "12 34 ")],
    ),
    (
        "range_cross_fallback.v",
        "aot_memfile_range_cross_fallback",
        "PASS memfile range cross fallback",
        &[("cross_range.txt", "12 34 ")],
    ),
    (
        "range_window.v",
        "aot_memfile_range_window",
        "PASS memfile range window",
        &[("window.txt", "@1\n11 22 ")],
    ),
    (
        "range_init.v",
        "aot_memfile_range_init",
        "PASS memfile range init",
        &[("init_range.txt", "12 34 ")],
    ),
    (
        "conditional.v",
        "aot_memfile_conditional",
        "PASS memfile conditional",
        &[("conditional.txt", "56 78 ")],
    ),
    (
        "case.v",
        "aot_memfile_case",
        "PASS memfile case",
        &[("case.txt", "30 31 ")],
    ),
    (
        "branch_call.v",
        "aot_memfile_branch_call",
        "PASS memfile branch call",
        &[("else.txt", "56 78 ")],
    ),
    (
        "nba_delay.v",
        "aot_memfile_nba_delay",
        "PASS memfile nba delay",
        &[("nba_delay.txt", "12 34 ")],
    ),
    (
        "nba_zero.v",
        "aot_memfile_nba_zero",
        "PASS memfile nba zero",
        &[("nba_zero.txt", "12 34 ")],
    ),
    (
        "nba_wait.v",
        "aot_memfile_nba_wait",
        "PASS memfile nba wait",
        &[("nba_wait.txt", "12 34 ")],
    ),
];

const ERROR_CASES: &[ErrorCase] = &[
    ("error.v", "aot_memfile_error", "PASS memfile error", ""),
    (
        "scope.v",
        "aot_memfile_scope",
        "PASS memfile scope",
        " (at child)",
    ),
];

const FALLBACK_CASES: &[FallbackCase] = &[
    (
        "range_unknown_fallback.v",
        "aot_memfile_range_unknown_fallback",
        "PASS memfile range unknown fallback",
        "memory file task range",
        Some(("unknown_range.txt", "12 34 ")),
    ),
    (
        "unknown_fallback.v",
        "aot_memfile_unknown_fallback",
        "PASS memfile unknown fallback",
        "memory file task unknown data",
        Some(("unknown.txt", "xx xx ")),
    ),
    (
        "multidriver_fallback.v",
        "aot_memfile_multidriver_fallback",
        "PASS memfile multidriver fallback",
        "memory file task unknown data",
        None,
    ),
    (
        "partial_fallback.v",
        "aot_memfile_partial_fallback",
        "PASS memfile partial fallback",
        "memory file task unknown data",
        Some(("partial.txt", "56 xx ")),
    ),
    (
        "nba_immediate_fallback.v",
        "aot_memfile_nba_immediate_fallback",
        "PASS memfile nba immediate fallback",
        "memory file task unknown data",
        Some(("nba_immediate.txt", "xx xx ")),
    ),
    (
        "loop_fallback.v",
        "aot_memfile_loop_fallback",
        "PASS memfile loop fallback",
        "memory file task unknown data",
        None,
    ),
    (
        "literal_unknown_fallback.v",
        "aot_memfile_literal_unknown_fallback",
        "PASS memfile literal unknown fallback",
        "memory file task unknown data",
        None,
    ),
];

struct Run {
    output: Output,
    dir: PathBuf,
}

fn scratch_dir() -> PathBuf {
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "hdlsim_aot_memfile_{}_{}",
        std::process::id(),
        unique
    ));
    std::fs::create_dir_all(&dir).expect("creates memory-file scratch dir");
    dir
}

fn run_fixture(file: &str, top: &str, aot: bool) -> Run {
    let dir = scratch_dir();
    for &(name, contents) in INPUT_FILES {
        std::fs::write(dir.join(name), contents).expect("writes memory-file input");
    }
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_memfile")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command
        .arg("--no-cache")
        .arg("--no-color")
        .arg("run")
        .current_dir(&dir);
    if !aot {
        command.arg("--no-aot");
    }
    let output = command
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs");
    Run { output, dir }
}

fn run_fixture_4state(file: &str, top: &str, aot: bool) -> Run {
    let dir = scratch_dir();
    for &(name, contents) in INPUT_FILES {
        std::fs::write(dir.join(name), contents).expect("writes memory-file input");
    }
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_memfile")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command
        .arg("--no-cache")
        .arg("--no-color")
        .arg("run")
        .current_dir(&dir);
    if aot {
        command.arg("--aot-4state");
    } else {
        command.arg("--no-aot");
    }
    let output = command
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs");
    Run { output, dir }
}

fn run_cached_fixture(file: &str, top: &str, dir: &std::path::Path) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_memfile")
        .join(file);
    Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-color")
        .arg("--cache-dir")
        .arg(dir.join("cache"))
        .arg("run")
        .current_dir(dir)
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

fn transcript(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .map(str::to_string)
        .collect()
}

fn image(run: &Run, name: &str) -> Vec<u8> {
    std::fs::read(run.dir.join(name)).expect("memory image exists")
}

fn assert_success(run: &Run, expected: &str) {
    assert_output_success(&run.output, expected);
}

fn assert_output_success(output: &Output, expected: &str) {
    let text = text(output);
    assert!(
        output.status.success() && text.contains(expected) && !text.contains("FAIL"),
        "fixture failed\n{text}"
    );
}

fn assert_aot(run: &Run) {
    assert_aot_output(&run.output);
}

fn assert_aot_output(output: &Output) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "fixture must execute through AOT\n{stderr}"
    );
}

fn assert_fallback(run: &Run, diagnostic: &str) {
    let stderr = String::from_utf8_lossy(&run.output.stderr);
    assert!(
        stderr.contains(diagnostic)
            && stderr.contains("falling back to interpreter")
            && !stderr.contains("AOT run"),
        "fixture must fall back explicitly\n{stderr}"
    );
}

#[test]
fn known_memory_images_match_interpreter_through_aot() {
    for &(file, top, pass, images) in IMAGE_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_success(&interpreted, pass);
        assert_success(&compiled, pass);
        assert_eq!(
            transcript(&interpreted.output),
            transcript(&compiled.output)
        );
        assert_aot(&compiled);
        for &(name, expected) in images {
            assert_eq!(
                image(&interpreted, name),
                expected.as_bytes(),
                "{file}:{name}"
            );
            assert_eq!(image(&compiled, name), expected.as_bytes(), "{file}:{name}");
        }
    }
}

#[test]
fn memory_write_errors_match_interpreter_through_aot() {
    for &(file, top, pass, scope) in ERROR_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_success(&interpreted, pass);
        assert_success(&compiled, pass);
        assert_eq!(
            transcript(&interpreted.output),
            transcript(&compiled.output)
        );
        assert_aot(&compiled);
        let text = text(&compiled.output);
        assert!(text.contains("[error] cannot write memory file 'missing/out.txt':"));
        assert!(text.contains(&format!("{scope}{pass}")));
    }
}

#[test]
fn unsupported_memory_file_forms_use_interpreter_fallback() {
    for &(file, top, pass, diagnostic, expected_image) in FALLBACK_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_success(&interpreted, pass);
        assert_success(&compiled, pass);
        assert_eq!(
            transcript(&interpreted.output),
            transcript(&compiled.output)
        );
        assert_fallback(&compiled, diagnostic);
        if let Some((name, expected)) = expected_image {
            assert_eq!(
                image(&interpreted, name),
                expected.as_bytes(),
                "{file}:{name}"
            );
            assert_eq!(image(&compiled, name), expected.as_bytes(), "{file}:{name}");
        }
    }
}

#[test]
fn known_memory_reads_match_interpreter_through_aot() {
    for &(file, top, pass) in READ_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_success(&interpreted, pass);
        assert_success(&compiled, pass);
        assert_eq!(
            transcript(&interpreted.output),
            transcript(&compiled.output)
        );
        assert_aot(&compiled);
    }
}

#[test]
fn known_memory_reads_4state_match_interpreter_through_aot() {
    for &(file, top, pass) in READ_4STATE_CASES {
        let interpreted = run_fixture_4state(file, top, false);
        let compiled = run_fixture_4state(file, top, true);
        assert_success(&interpreted, pass);
        assert_success(&compiled, pass);
        assert_eq!(
            transcript(&interpreted.output),
            transcript(&compiled.output)
        );
        assert_aot(&compiled);
    }
}

#[test]
fn writemem_4state_match_interpreter_through_aot() {
    for &(file, top, pass, expected_image) in WRITEMEM_4STATE_CASES {
        let interpreted = run_fixture_4state(file, top, false);
        let compiled = run_fixture_4state(file, top, true);
        assert_success(&interpreted, pass);
        assert_success(&compiled, pass);
        assert_eq!(
            transcript(&interpreted.output),
            transcript(&compiled.output)
        );
        assert_aot(&compiled);
        if let Some((name, expected)) = expected_image {
            assert_eq!(
                image(&interpreted, name),
                expected.as_bytes(),
                "{file}:{name}"
            );
            assert_eq!(image(&compiled, name), expected.as_bytes(), "{file}:{name}");
        }
    }
}

#[test]
fn range_nba_images_match_interpreter_through_aot_4state() {
    let file = "range_nba_fallback.v";
    let top = "aot_memfile_range_nba_fallback";
    let pass = "PASS memfile range nba fallback";
    let interpreted = run_fixture_4state(file, top, false);
    let compiled = run_fixture_4state(file, top, true);
    assert_success(&interpreted, pass);
    assert_success(&compiled, pass);
    assert_eq!(
        transcript(&interpreted.output),
        transcript(&compiled.output)
    );
    assert_aot(&compiled);
    for (name, expected) in [
        ("nba_range.txt", "12 34 "),
        ("nba_initialized_immediate.txt", "12 "),
        ("nba_initialized_delayed.txt", "12 34 "),
    ] {
        assert_eq!(image(&interpreted, name), expected.as_bytes(), "{name}");
        assert_eq!(image(&compiled, name), expected.as_bytes(), "{name}");
    }
}

#[test]
fn readmem_cache_tracks_input_contents() {
    let file = "read_cache.v";
    let top = "aot_memfile_read_cache";
    let pass = "PASS memfile read cache";
    let interpreted = run_fixture(file, top, false);
    assert_success(&interpreted, pass);
    let dir = scratch_dir();
    std::fs::write(dir.join("read.txt"), "12 34 ").expect("writes initial readmem input");
    let first = run_cached_fixture(file, top, &dir);
    assert_output_success(&first, pass);
    assert_aot_output(&first);
    assert_eq!(transcript(&interpreted.output), transcript(&first));

    std::fs::write(dir.join("read.txt"), "56 78 ").expect("writes changed readmem input");
    let second = run_cached_fixture(file, top, &dir);
    assert_output_success(&second, pass);
    assert_aot_output(&second);
    assert!(String::from_utf8_lossy(&second.stdout).contains("read_cache=56 78"));
    let second_err = String::from_utf8_lossy(&second.stderr);
    assert!(
        second_err.contains("AOT codegen") && !second_err.contains("AOT cache hit"),
        "changed input must regenerate the binary\n{second_err}"
    );

    let third = run_cached_fixture(file, top, &dir);
    assert_output_success(&third, pass);
    assert_aot_output(&third);
    assert!(String::from_utf8_lossy(&third.stdout).contains("read_cache=56 78"));
    let third_err = String::from_utf8_lossy(&third.stderr);
    assert!(
        third_err.contains("AOT cache hit"),
        "unchanged input must reuse the binary\n{third_err}"
    );
}

#[test]
fn dynamic_filename_match_interpreter_through_aot() {
    let file = "name_fallback.v";
    let top = "aot_memfile_name_fallback";
    let pass = "PASS memfile name fallback";
    let interpreted = run_fixture(file, top, false);
    let compiled = run_fixture(file, top, true);
    assert_success(&interpreted, pass);
    assert_success(&compiled, pass);
    assert_eq!(
        transcript(&interpreted.output),
        transcript(&compiled.output)
    );
    assert_aot(&compiled);
}

#[test]
fn non_memory_target_match_interpreter_through_aot() {
    let file = "target_fallback.v";
    let top = "aot_memfile_target_fallback";
    let pass = "PASS memfile target fallback";
    let interpreted = run_fixture(file, top, false);
    let compiled = run_fixture(file, top, true);
    assert_success(&interpreted, pass);
    assert_success(&compiled, pass);
    assert_eq!(
        transcript(&interpreted.output),
        transcript(&compiled.output)
    );
    assert_aot(&compiled);
}
