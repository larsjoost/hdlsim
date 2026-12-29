//! AOT literal user-function folding and explicit-fallback coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str)] = &[
    ("basic.v", "PASS const func basic"),
    ("cont.v", "PASS const func cont"),
    ("overflow.v", "PASS const func overflow"),
    (
        "nested_literal_body.v",
        "PASS const func nested literal body",
    ),
    ("nested_body.v", "PASS const func nested body"),
    (
        "nested_runtime_callee.v",
        "PASS const func nested runtime callee",
    ),
    // Boundary shift: the legacy proof now admits equality compares and
    // single-bit writes on plain (non-chunked, ≤128-bit) wide slots —
    // gen_bin_compare and the slot bit-write codegen are width-safe at
    // those widths, and both backends agree on these fixtures' values.
    // The chunked (>128-bit) side still falls back; the unproven-read
    // (X-vs-0) guard is untouched — see wide_local_uninit_fallback.
    (
        "wide_compare_fallback.v",
        "PASS const func wide compare fallback",
    ),
    (
        "wide_local_compare_fallback.v",
        "PASS const func wide local compare fallback",
    ),
    (
        "wide_literal_reductions.v",
        "PASS const func wide literal reductions",
    ),
    (
        "wide_return_partial_fallback.v",
        "PASS const func wide return partial fallback",
    ),
    (
        "wide_local_partial_fallback.v",
        "PASS const func wide local partial fallback",
    ),
    ("nested_case.v", "PASS const func nested case"),
    ("nested_chain.v", "PASS const func nested chain"),
    (
        "nested_forward_leaf.v",
        "PASS const func nested forward leaf",
    ),
    // Direct self-recursion: admitted since the call_guard depth counter
    // (Cell<u64> on Sim, MAX_FN_DEPTH=10_000) prevents stack overflow.
    ("nested_recursion.v", "PASS const func nested recursion"),
    ("local.v", "PASS const func local"),
    ("local_reassign.v", "PASS const func local reassign"),
    ("local_partial.v", "PASS const func local partial"),
    // A real local in a function body: the frame slot holds the IEEE-754
    // bit pattern (the `local_kinds` typing the AOT shares with real
    // signals), so the value crosses the function boundary identically.
    (
        "local_real_fallback.v",
        "PASS const func local real fallback",
    ),
    ("control.v", "PASS const func control"),
    ("control_local.v", "PASS const func control local"),
    ("control_no_else.v", "PASS const func control no else"),
    ("control_wide.v", "PASS const func control wide"),
    ("wide_arg.v", "PASS const func wide arg"),
    ("wide_arg_128.v", "PASS const func wide arg 128"),
    ("wide_arg_expr.v", "PASS const func wide arg expr"),
    ("wide_return.v", "PASS const func wide return"),
    ("wide_return_expr.v", "PASS const func wide return expr"),
    ("wide_local.v", "PASS const func wide local"),
    (
        "control_selected_partial.v",
        "PASS const func control selected partial",
    ),
    ("case.v", "PASS const func case"),
    // A case-choice literal narrower than the case expression is now
    // accepted on value fit (the old rule required equal widths), so the
    // former choice-width fallback fixtures demonstrate AOT acceptance;
    // the value-overflow side stays a fallback (FALLBACK_CASES).
    (
        "case_choice_width_fallback.v",
        "PASS const func case choice width fallback",
    ),
    (
        "case_choice_width_runtime_fallback.v",
        "PASS const func case choice width runtime fallback",
    ),
    ("case_local.v", "PASS const func case local"),
    ("case_runtime.v", "PASS const func case runtime"),
    (
        "case_selected_partial.v",
        "PASS const func case selected partial",
    ),
    ("partial_runtime.v", "PASS const func partial runtime"),
    (
        "partial_dynamic_runtime.v",
        "PASS const func partial dynamic runtime",
    ),
    (
        "partial_dynamic_width64.v",
        "PASS const func partial dynamic width64",
    ),
    (
        "partial_dynamic_signed.v",
        "PASS const func partial dynamic signed",
    ),
    (
        "partial_dynamic_expr.v",
        "PASS const func partial dynamic expr",
    ),
    (
        "partial_dynamic_expr_left.v",
        "PASS const func partial dynamic expr left",
    ),
    (
        "partial_dynamic_expr_left_sub.v",
        "PASS const func partial dynamic expr left sub",
    ),
    (
        "partial_dynamic_sub.v",
        "PASS const func partial dynamic sub",
    ),
    (
        "partial_dynamic_expr_local.v",
        "PASS const func partial dynamic expr local",
    ),
    (
        "partial_dynamic_expr_width64.v",
        "PASS const func partial dynamic expr width64",
    ),
    (
        "partial_dynamic_sel_runtime.v",
        "PASS const func partial dynamic sel runtime",
    ),
    (
        "partial_dynamic_sel_width64.v",
        "PASS const func partial dynamic sel width64",
    ),
    (
        "partial_dynamic_sel_local.v",
        "PASS const func partial dynamic sel local",
    ),
    (
        "partial_dynamic_sel_expr.v",
        "PASS const func partial dynamic sel expr",
    ),
    (
        "partial_dynamic_sel_expr_left.v",
        "PASS const func partial dynamic sel expr left",
    ),
    (
        "partial_dynamic_sel_expr_left_sub.v",
        "PASS const func partial dynamic sel expr left sub",
    ),
    (
        "partial_dynamic_sel_expr_left_sub_minus.v",
        "PASS const func partial dynamic sel expr left sub minus",
    ),
    (
        "partial_dynamic_sel_sub.v",
        "PASS const func partial dynamic sel sub",
    ),
    (
        "partial_dynamic_sel_minus.v",
        "PASS const func partial dynamic sel minus",
    ),
    (
        "partial_dynamic_sel_expr_width64.v",
        "PASS const func partial dynamic sel expr width64",
    ),
    (
        "partial_return_initialized.v",
        "PASS const func partial return initialized",
    ),
    (
        "partial_ascending_bit.v",
        "PASS const func partial ascending bit",
    ),
    ("partial_width64.v", "PASS const func partial width64"),
    ("partial_rhs_width.v", "PASS const func partial rhs width"),
    ("dynamic_fallback.v", "PASS const func dynamic fallback"),
    ("width_fallback.v", "PASS const func width fallback"),
    (
        "local_width_fallback.v",
        "PASS const func local width fallback",
    ),
    // Boundary shift: a runtime-bounds slice write after a whole write is
    // sound — every bit is written before any read (the whole write), the
    // runtime write clamps through hdl_sel_write exactly like the
    // interpreter's clamp_slice_bounds, and the implicit Verilog return
    // reads a fully-written return slot. The unproven-read boundary these
    // used to pin stays covered by partial_return_uninit_fallback (no
    // whole write → interpreter x vs AOT 0 → fallback).
    (
        "partial_dynamic_sel_runtime_fallback.v",
        "PASS const func partial dynamic sel runtime fallback",
    ),
    (
        "partial_dynamic_sel_minus_fallback.v",
        "PASS const func partial dynamic sel minus fallback",
    ),
    (
        "partial_dynamic_sel_minus_wide_fallback.v",
        "PASS const func partial dynamic sel minus wide fallback",
    ),
    (
        "partial_dynamic_sel_expr_wide_fallback.v",
        "PASS const func partial dynamic sel expr wide fallback",
    ),
    (
        "partial_dynamic_sel_expr_left_wide_fallback.v",
        "PASS const func partial dynamic sel expr left wide fallback",
    ),
    (
        "partial_dynamic_sel_mismatch_fallback.v",
        "PASS const func partial dynamic sel mismatch fallback",
    ),
    // Boundary shift: integer Add/Pow on ≤128-bit slots ride native u128 —
    // gen_bin_pow's masked square-and-multiply and the arithmetic family
    // mirror the interpreter's arith_pow/arith exactly at these widths
    // (memories #1063/#1067), and both backends agree on these fixtures'
    // values. The overflow side (>128-bit chunked slots) stays guarded by
    // wide_arg_overflow_fallback/wide_return_overflow_fallback.
    ("wide_pow_fallback.v", "PASS const func wide pow fallback"),
    (
        "wide_return_add_fallback.v",
        "PASS const func wide return add fallback",
    ),
    (
        "wide_return_pow_fallback.v",
        "PASS const func wide return pow fallback",
    ),
];

const FALLBACK_CASES: &[(&str, &str)] = &[
    (
        "control_unknown_fallback.v",
        "PASS const func control unknown fallback",
    ),
    (
        "case_unknown_fallback.v",
        "PASS const func case unknown fallback",
    ),
    ("case_wide_fallback.v", "PASS const func case wide fallback"),
    (
        "wide_arg_overflow_fallback.v",
        "PASS const func wide arg overflow fallback",
    ),
    (
        "wide_return_overflow_fallback.v",
        "PASS const func wide return overflow fallback",
    ),
    (
        "wide_return_compare_fallback.v",
        "PASS const func wide return compare fallback",
    ),
    (
        "wide_return_display_fallback.v",
        "PASS const func wide return display fallback",
    ),
    (
        "wide_return_shift_fallback.v",
        "PASS const func wide return shift fallback",
    ),
    (
        "wide_return_repeat_fallback.v",
        "PASS const func wide return repeat fallback",
    ),
    (
        "wide_return_index_fallback.v",
        "PASS const func wide return index fallback",
    ),
    (
        "wide_return_case_fallback.v",
        "PASS const func wide return case fallback",
    ),
    (
        "wide_local_reduce_fallback.v",
        "PASS const func wide local reduce fallback",
    ),
    (
        "wide_local_overflow_fallback.v",
        "PASS const func wide local overflow fallback",
    ),
    (
        "wide_local_uninit_fallback.v",
        "PASS const func wide local uninit fallback",
    ),
    (
        "wide_partial_fallback.v",
        "PASS const func wide partial fallback",
    ),
    (
        "wide_reduce_fallback.v",
        "PASS const func wide reduce fallback",
    ),
    (
        "wide_reduce_runtime_fallback.v",
        "PASS const func wide reduce runtime fallback",
    ),
    (
        "wide_reduce_unknown_literal_fallback.v",
        "PASS const func wide reduce unknown literal fallback",
    ),
    (
        "wide_shift_fallback.v",
        "PASS const func wide shift fallback",
    ),
    (
        "wide_unknown_fallback.v",
        "PASS const func wide unknown fallback",
    ),
    (
        // A choice literal whose VALUE overflows the case expression
        // width never value-fits — the boundary the value-fit rule keeps.
        "case_choice_value_overflow_fallback.v",
        "PASS const func case choice value overflow fallback",
    ),
    (
        "case_uninit_runtime_fallback.v",
        "PASS const func case uninit runtime fallback",
    ),
    (
        "case_matching_fallback.v",
        "PASS const func case matching fallback",
    ),
    (
        "local_uninit_fallback.v",
        "PASS const func local uninit fallback",
    ),
    (
        "nested_unsupported_callee_fallback.v",
        "PASS const func nested unsupported callee fallback",
    ),
    (
        "nested_width_fallback.v",
        "PASS const func nested width fallback",
    ),
    (
        "partial_uninit_runtime_fallback.v",
        "PASS const func partial uninit runtime fallback",
    ),
    (
        "partial_if_uninit_fallback.v",
        "PASS const func partial if uninit fallback",
    ),
    (
        "partial_return_uninit_fallback.v",
        "PASS const func partial return uninit fallback",
    ),
    (
        "partial_dynamic_expr_wide_fallback.v",
        "PASS const func partial dynamic expr wide fallback",
    ),
    (
        "partial_dynamic_expr_left_wide_fallback.v",
        "PASS const func partial dynamic expr left wide fallback",
    ),
    (
        "partial_dynamic_expr_left_sub_wide_fallback.v",
        "PASS const func partial dynamic expr left sub wide fallback",
    ),
    (
        "partial_dynamic_expr_op_fallback.v",
        "PASS const func partial dynamic expr op fallback",
    ),
    (
        "partial_dynamic_expr_uninit_fallback.v",
        "PASS const func partial dynamic expr uninit fallback",
    ),
    (
        "partial_dynamic_uninit_fallback.v",
        "PASS const func partial dynamic uninit fallback",
    ),
    (
        "partial_dynamic_width_fallback.v",
        "PASS const func partial dynamic width fallback",
    ),
    (
        "partial_dynamic_sel_uninit_fallback.v",
        "PASS const func partial dynamic sel uninit fallback",
    ),
    (
        "partial_bounds_runtime_fallback.v",
        "PASS const func partial bounds runtime fallback",
    ),
    (
        "partial_reversed_fallback.v",
        "PASS const func partial reversed fallback",
    ),
];

fn run_fixture(file: &str, aot: bool) -> Output {
    let stem = file
        .strip_suffix(".v")
        .expect("fixture has a Verilog extension");
    let top = format!("aot_const_func_{stem}");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_const_func")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command.arg("--no-cache").arg("--no-color").arg("run");
    if !aot {
        command.arg("--no-aot");
    }
    command
        .args(["--top", &top, "--max-wall", "30s"])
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

fn assert_success(output: &Output, expected: &str) {
    let text = text(output);
    assert!(
        output.status.success() && text.contains(expected) && !text.contains("FAIL"),
        "fixture failed\n{text}"
    );
}

fn assert_aot(output: &Output) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("AOT run") && !stderr.contains("falling back to interpreter"),
        "fixture must execute through AOT\n{stderr}"
    );
}

fn assert_fallback(output: &Output, diagnostic: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(diagnostic)
            && stderr.contains("falling back to interpreter")
            && !stderr.contains("AOT run"),
        "fixture must fall back explicitly\n{stderr}"
    );
}

#[test]
fn proven_literal_calls_execute_through_aot() {
    for &(file, expected) in PASS_CASES {
        let interpreted = run_fixture(file, false);
        let compiled = run_fixture(file, true);
        assert_success(&interpreted, expected);
        assert_success(&compiled, expected);
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        assert_aot(&compiled);
    }
}

#[test]
fn unproven_function_calls_use_interpreter_fallback() {
    for &(file, expected) in FALLBACK_CASES {
        let interpreted = run_fixture(file, false);
        let compiled = run_fixture(file, true);
        assert_success(&interpreted, expected);
        assert_success(&compiled, expected);
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        assert_fallback(&compiled, "unsupported expr");
    }
}

#[test]
fn unbounded_recursion_hits_depth_guard_not_stack_overflow() {
    // A function with no base case recurses until the call_guard depth
    // counter trips MAX_FN_DEPTH. The AOT binary must panic cleanly with
    // the guard message rather than overflowing the native stack.
    let compiled = run_fixture("unbounded_recursion.v", true);
    let stderr = String::from_utf8_lossy(&compiled.stderr);
    assert!(
        !compiled.status.success(),
        "unbounded recursion must not succeed\n{stderr}"
    );
    assert!(
        stderr.contains("AOT runaway recursion"),
        "depth guard panic message\n{stderr}"
    );
    assert!(
        !stderr.contains("stack overflow") && !stderr.contains("SIGSEGV"),
        "clean panic, not a stack overflow\n{stderr}"
    );
}
