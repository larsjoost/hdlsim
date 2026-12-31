//! AOT character-image execution and dynamic image differential coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str, &str, usize)] = &[
    (
        "boolean_fallback.vhd",
        "aot_tostring_boolean_fallback",
        "PASS tostring boolean fallback",
        "[note] bool=true",
        1,
    ),
    (
        "integer_fallback.vhd",
        "aot_tostring_integer_fallback",
        "PASS tostring integer fallback",
        "[note] int_negative=-7",
        2,
    ),
    (
        "enum_fallback.vhd",
        "aot_tostring_enum_fallback",
        "PASS tostring enum fallback",
        "[note] state=run",
        1,
    ),
    (
        "vector_fallback.vhd",
        "aot_tostring_vector_fallback",
        "PASS tostring vector fallback",
        "[note] vector=5",
        3,
    ),
    (
        "real_fallback.vhd",
        "aot_tostring_real_fallback",
        "PASS tostring real fallback",
        "[note] real_zero=0.000000e+00",
        5,
    ),
];

const AOT_4STATE_CASES: &[(&str, &str, &str, &str, usize)] = &[(
    "vector_unknown.vhd",
    "aot_tostring_vector_unknown",
    "PASS tostring vector unknown",
    "[note] vector_z=x",
    2,
)];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let flag = (!aot).then_some("--no-aot");
    run_fixture_flag(file, top, flag)
}

fn run_fixture_4state(file: &str, top: &str, aot: bool) -> Output {
    let flag = if aot { "--aot-4state" } else { "--no-aot" };
    run_fixture_flag(file, top, Some(flag))
}

fn run_fixture_flag(file: &str, top: &str, flag: Option<&str>) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_tostring")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
    if let Some(flag) = flag {
        command.arg(flag);
    }
    command
        .args(["--top", top, "--max-wall", "30s"])
        .arg(fixture)
        .output()
        .expect("hdlsim runs")
}

fn text(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn notes(output: &Output) -> Vec<String> {
    let (stdout, _) = text(output);
    stdout
        .lines()
        .filter_map(|line| line.find("[note]").map(|index| line[index..].to_string()))
        .collect()
}

fn assert_aot_success(output: &Output, expected: &str, note: &str, file: &str) {
    let (stdout, stderr) = text(output);
    assert!(
        output.status.success()
            && stdout.contains(expected)
            && stdout.contains(note)
            && !stdout.contains("FAIL")
            && !stderr.contains("FAIL")
            && stderr.contains("AOT run")
            && !stderr.contains("falling back to interpreter"),
        "AOT fixture {file} failed\n{stdout}{stderr}"
    );
}

#[test]
fn one_bit_character_images_execute_through_aot() {
    let interpreted = run_fixture("char.vhd", "aot_tostring_char", false);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("6 assertion(s) evaluated")
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    for compiled in [
        run_fixture("char.vhd", "aot_tostring_char", true),
        run_fixture_4state("char.vhd", "aot_tostring_char", true),
    ] {
        assert_aot_success(
            &compiled,
            "PASS tostring char",
            "[note] char='1'",
            "char.vhd",
        );
        assert_eq!(notes(&interpreted), notes(&compiled));
        assert_eq!(
            notes(&compiled),
            vec!["[note] char='1'", "[note] PASS tostring char"]
        );
    }
}

fn check_case(
    file: &str,
    top: &str,
    expected: &str,
    note: &str,
    assertions: usize,
    four_state: bool,
) {
    let interpreted = run_fixture(file, top, false);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains(expected)
            && interpreted_out.contains(&format!("{assertions} assertion(s) evaluated"))
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
    );
    let compiled = if four_state {
        vec![run_fixture_4state(file, top, true)]
    } else {
        vec![
            run_fixture(file, top, true),
            run_fixture_4state(file, top, true),
        ]
    };
    for output in compiled {
        assert_aot_success(&output, expected, note, file);
        assert_eq!(notes(&interpreted), notes(&output), "fixture {file}");
    }
}

#[test]
fn dynamic_images_execute_through_aot_in_both_modes() {
    for &(file, top, expected, note, assertions) in AOT_CASES {
        check_case(file, top, expected, note, assertions, false);
    }
}

#[test]
fn unknown_vector_images_execute_through_aot_4state() {
    for &(file, top, expected, note, assertions) in AOT_4STATE_CASES {
        check_case(file, top, expected, note, assertions, true);
    }
}

#[test]
fn unknown_vector_images_keep_2state_fallback() {
    let interpreted = run_fixture("vector_unknown.vhd", "aot_tostring_vector_unknown", false);
    let compiled = run_fixture("vector_unknown.vhd", "aot_tostring_vector_unknown", true);
    let (stdout, stderr) = text(&compiled);
    assert!(
        compiled.status.success()
            && stdout.contains("PASS tostring vector unknown")
            && stderr.contains("unsupported tostring expr")
            && stderr.contains("falling back to interpreter")
            && !stderr.contains("AOT run"),
        "unknown 2-state images must use the interpreter\n{stdout}{stderr}"
    );
    assert_eq!(notes(&interpreted), notes(&compiled));
}
