use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    (
        "bit_read_const_inrange.v",
        "bit_read_const_inrange",
        "PASS bit read const inrange",
    ),
    (
        "bit_write_const_oob.v",
        "bit_write_const_oob",
        "PASS bit write const oob",
    ),
    (
        "bit_write_dynamic_oob.v",
        "bit_write_dynamic_oob",
        "PASS bit write dynamic oob",
    ),
    (
        "bit_write_dynamic_inrange.v",
        "bit_write_dynamic_inrange",
        "PASS bit write dynamic inrange",
    ),
    (
        "bit_write_u128_oob.v",
        "bit_write_u128_oob",
        "PASS bit write u128 oob",
    ),
    (
        "sel_write_const_oob.v",
        "sel_write_const_oob",
        "PASS sel write const oob",
    ),
    (
        "sel_write_far_oob.v",
        "sel_write_far_oob",
        "PASS sel write far oob",
    ),
    (
        "sel_write_partial_oob.v",
        "sel_write_partial_oob",
        "PASS sel write partial oob",
    ),
    (
        "sel_read_partial_oob.v",
        "sel_read_partial_oob",
        "PASS sel read partial oob",
    ),
    (
        "sel_read_full_oob.v",
        "sel_read_full_oob",
        "PASS sel read full oob",
    ),
    (
        "sel_read_full_oob_msb.v",
        "sel_read_full_oob_msb",
        "PASS sel read full oob msb",
    ),
    (
        "sel_read_dynamic_full_oob.v",
        "sel_read_dynamic_full_oob",
        "PASS sel read dynamic full oob",
    ),
    (
        "sel_read_u128_partial_oob.v",
        "sel_read_u128_partial_oob",
        "PASS sel read u128 partial oob",
    ),
    (
        "cont_sel_write_huge.v",
        "cont_sel_write_huge",
        "PASS cont sel write huge",
    ),
    (
        "cont_sel_write_partial.v",
        "cont_sel_write_partial",
        "PASS cont sel write partial",
    ),
    (
        "cont_sel_write_reversed.v",
        "cont_sel_write_reversed",
        "PASS cont sel write reversed",
    ),
    ("sel_write_huge.v", "sel_write_huge", "PASS sel write huge"),
    (
        "sel_write_partial_clamp.v",
        "sel_write_partial_clamp",
        "PASS sel write partial clamp",
    ),
    (
        "sel_write_reversed.v",
        "sel_write_reversed",
        "PASS sel write reversed",
    ),
    (
        "sel_write_reversed_oob.v",
        "sel_write_reversed_oob",
        "PASS sel write reversed oob",
    ),
    (
        "wide_sel_write_far_oob.v",
        "wide_sel_write_far_oob",
        "PASS wide sel write far oob",
    ),
    (
        "wide_sel_write_partial.v",
        "wide_sel_write_partial",
        "PASS wide sel write partial",
    ),
];

/// Out-of-range bit-select reads diverge by design: the kernel reads X,
/// the AOT 2-state model (the Verilator model) reads a defined 0.
const TWO_STATE_CASES: &[(&str, &str)] = &[
    ("bit_read_const_oob.v", "bit_read_const_oob"),
    ("bit_read_dynamic_oob.v", "bit_read_dynamic_oob"),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_oob_select")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("run");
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

fn transcript(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.starts_with("hdlsim:"))
        .map(|line| {
            line.find("[note]")
                .map_or_else(|| line.to_string(), |index| line[index..].to_string())
        })
        .collect()
}

#[test]
fn oob_select_forms_match_interpreter_through_aot() {
    for &(file, top, expected) in AOT_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success()
                && interpreted_out.contains(expected)
                && !interpreted_out.contains("FAIL")
                && !interpreted_err.contains("FAIL"),
            "interpreter fixture {file} failed\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains(expected)
                && !compiled_out.contains("FAIL")
                && !compiled_err.contains("FAIL"),
            "AOT fixture {file} failed\n{compiled_out}{compiled_err}"
        );
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{compiled_err}"
        );
    }
}

#[test]
fn oob_bit_reads_are_defined_zero_in_the_two_state_model() {
    for &(file, top) in TWO_STATE_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success() && interpreted_out.contains("b=x"),
            "interpreter fixture {file} must read x on an out-of-range bit select\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success()
                && compiled_out.contains("b=0")
                && compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "AOT fixture {file} must read a defined 0 through AOT\n{compiled_out}{compiled_err}"
        );
    }
}
