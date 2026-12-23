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
        "read_fallback.v",
        "aot_memfile_read_fallback",
        "PASS memfile read fallback",
        "syscall 'readmemh'",
        None,
    ),
    (
        "name_fallback.v",
        "aot_memfile_name_fallback",
        "PASS memfile name fallback",
        "memory file task filename",
        None,
    ),
    (
        "target_fallback.v",
        "aot_memfile_target_fallback",
        "PASS memfile target fallback",
        "memory file task memory",
        None,
    ),
    (
        "range_unknown_fallback.v",
        "aot_memfile_range_unknown_fallback",
        "PASS memfile range unknown fallback",
        "memory file task range",
        Some(("unknown_range.txt", "12 34 ")),
    ),
    (
        "range_expr_fallback.v",
        "aot_memfile_range_expr_fallback",
        "PASS memfile range expr fallback",
        "memory file task range",
        None,
    ),
    (
        "range_nba_fallback.v",
        "aot_memfile_range_nba_fallback",
        "PASS memfile range nba fallback",
        "memory file task range",
        None,
    ),
    (
        "range_multidriver_fallback.v",
        "aot_memfile_range_multidriver_fallback",
        "PASS memfile range multidriver fallback",
        "memory file task range",
        None,
    ),
    (
        "range_cross_fallback.v",
        "aot_memfile_range_cross_fallback",
        "PASS memfile range cross fallback",
        "memory file task range",
        None,
    ),
    (
        "range_control_fallback.v",
        "aot_memfile_range_control_fallback",
        "PASS memfile range control fallback",
        "memory file task range",
        None,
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

fn run_fixture(file: &str, top: &str, aot: bool) -> Run {
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "hdlsim_aot_memfile_{}_{}",
        std::process::id(),
        unique
    ));
    std::fs::create_dir_all(&dir).expect("creates memory-file scratch dir");
    std::fs::write(dir.join("read.txt"), "12 34 ").expect("writes readmem input");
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
        command.arg("--aot");
    }
    let output = command
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs");
    Run { output, dir }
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
    let text = text(&run.output);
    assert!(
        run.output.status.success() && text.contains(expected) && !text.contains("FAIL"),
        "fixture failed\n{text}"
    );
}

fn assert_aot(run: &Run) {
    let stderr = String::from_utf8_lossy(&run.output.stderr);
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
