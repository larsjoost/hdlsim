//! AOT character-image execution and explicit fallback coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

const FALLBACK_CASES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "boolean_fallback.vhd",
        "aot_tostring_boolean_fallback",
        "PASS tostring boolean fallback",
        "unsupported tostring expr",
        "[note] bool=true",
    ),
    (
        "integer_fallback.vhd",
        "aot_tostring_integer_fallback",
        "PASS tostring integer fallback",
        "unsupported tostring expr",
        "[note] int=7",
    ),
    (
        "enum_fallback.vhd",
        "aot_tostring_enum_fallback",
        "PASS tostring enum fallback",
        "unsupported tostring expr",
        "[note] state=run",
    ),
    (
        "vector_fallback.vhd",
        "aot_tostring_vector_fallback",
        "PASS tostring vector fallback",
        "unsupported tostring expr",
        "[note] vector=5",
    ),
    (
        "real_fallback.vhd",
        "aot_tostring_real_fallback",
        "PASS tostring real fallback",
        "unsupported expr",
        "[note] real=2.500000e+00",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_tostring")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
    if !aot {
        command.arg("--no-aot");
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

#[test]
fn one_bit_character_images_execute_through_aot() {
    let interpreted = run_fixture("char.vhd", "aot_tostring_char", false);
    let compiled = run_fixture("char.vhd", "aot_tostring_char", true);
    let (interpreted_out, interpreted_err) = text(&interpreted);
    let (compiled_out, compiled_err) = text(&compiled);
    assert!(
        interpreted.status.success()
            && interpreted_out.contains("6 assertion(s) evaluated")
            && !interpreted_out.contains("FAIL")
            && !interpreted_err.contains("FAIL"),
        "interpreter fixture failed\n{interpreted_out}{interpreted_err}"
    );
    assert!(
        compiled.status.success()
            && !compiled_out.contains("FAIL")
            && !compiled_err.contains("FAIL"),
        "AOT fixture failed\n{compiled_out}{compiled_err}"
    );
    assert_eq!(notes(&interpreted), notes(&compiled));
    assert_eq!(
        notes(&compiled),
        vec!["[note] char='1'", "[note] PASS tostring char"]
    );
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "character images must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn variable_width_images_use_interpreter_fallback() {
    for &(file, top, expected, diagnostic, note) in FALLBACK_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success()
                && interpreted_out.contains(expected)
                && interpreted_out.contains("1 assertion(s) evaluated")
                && !interpreted_err.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && compiled_out.contains(note)
                && compiled_err.contains(diagnostic)
                && compiled_err.contains("falling back to interpreter")
                && !compiled_err.contains("AOT run"),
            "fixture {file} must fall back explicitly\n{compiled_out}{compiled_err}"
        );
        assert_eq!(notes(&interpreted), notes(&compiled), "fixture {file}");
    }
}
