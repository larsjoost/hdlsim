//! AOT procedural-continuous-assignment execution and fallback coverage.

use std::path::PathBuf;
use std::process::{Command, Output};

const AOT_CASES: &[(&str, &str, &str)] = &[
    ("constant.v", "aot_pca_constant", "PASS pca constant"),
    ("stateless.v", "aot_pca_stateless", "PASS pca stateless"),
    ("dynamic.v", "aot_pca_dynamic", "PASS pca dynamic"),
    ("replace.v", "aot_pca_replace", "PASS pca replace"),
    (
        "stateless_dynamic.v",
        "aot_pca_stateless_dynamic",
        "PASS pca stateless dynamic",
    ),
    ("continuous.v", "aot_pca_continuous", "PASS pca continuous"),
    ("call.v", "aot_pca_call", "PASS pca call"),
    ("call_chain.v", "aot_pca_call_chain", "PASS pca call chain"),
    (
        "direct_random.v",
        "aot_pca_direct_random",
        "PASS pca direct random",
    ),
    (
        "call_arg_fallback.v",
        "aot_pca_call_arg_fallback",
        "PASS pca call argument fallback",
    ),
    (
        "bitwise_wrapper.v",
        "aot_pca_bitwise_wrapper",
        "PASS pca bitwise wrapper",
    ),
    (
        "multi_fallback.v",
        "aot_pca_multi_fallback",
        "PASS pca multi fallback",
    ),
    ("overlay.v", "aot_pca_overlay", "PASS pca overlay"),
    (
        "write_blocked.v",
        "aot_pca_write_blocked",
        "PASS pca write blocked",
    ),
    (
        "write_resume.v",
        "aot_pca_write_resume",
        "PASS pca write resume",
    ),
    (
        "nba_blocked.v",
        "aot_pca_nba_blocked",
        "PASS pca nba blocked",
    ),
    (
        "const_blocked.v",
        "aot_pca_const_blocked",
        "PASS pca const blocked",
    ),
    ("reassign.v", "aot_pca_reassign", "PASS pca reassign"),
    (
        "deassign_only.v",
        "aot_pca_deassign_only",
        "PASS pca deassign only",
    ),
    (
        "net_overlay.v",
        "aot_pca_net_overlay",
        "PASS pca net overlay",
    ),
    (
        "net_driver_cycle.v",
        "aot_pca_net_driver_cycle",
        "PASS pca net driver cycle",
    ),
    (
        "net_dynamic_rhs.v",
        "aot_pca_net_dynamic_rhs",
        "PASS pca net dynamic rhs",
    ),
    (
        "net_force_fallback.v",
        "aot_pca_net_force_fallback",
        "PASS pca net force fallback",
    ),
    // Direct self-recursion admitted since PR #565 (call_guard depth counter).
    (
        "call_recursion.v",
        "aot_pca_call_recursion",
        "PASS pca call recursion",
    ),
    (
        "select_fallback.v",
        "aot_pca_select_fallback",
        "PASS pca select fallback",
    ),
    (
        "net_partial_driver_fallback.v",
        "aot_pca_net_partial_driver_fallback",
        "PASS pca net partial driver fallback",
    ),
    (
        "continuous_fallback.v",
        "aot_pca_continuous_fallback",
        "PASS pca continuous fallback",
    ),
    (
        "feedback_fallback.v",
        "aot_pca_feedback_fallback",
        "PASS pca feedback fallback",
    ),
    (
        "call_width_fallback.v",
        "aot_pca_call_width_fallback",
        "PASS pca call width fallback",
    ),
    ("chain.v", "aot_pca_chain", "PASS pca chain"),
];

const DIRECT_LOOP_CASE: (&str, &str) = ("direct_random_loop.v", "aot_pca_direct_random_loop");

const FALLBACK_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "unknown_fallback.v",
        "aot_pca_unknown_fallback",
        "PASS pca unknown fallback",
        "procedural continuous assignment RHS",
    ),
    (
        "expr_unknown_fallback.v",
        "aot_pca_expr_unknown_fallback",
        "PASS pca expression unknown fallback",
        "procedural continuous assignment RHS",
    ),
    (
        "direct_random_invalid_range.v",
        "aot_pca_direct_random_invalid_range",
        "PASS pca direct random invalid range",
        "procedural continuous assignment RHS",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    run_fixture_flags(file, top, if aot { &[] } else { &["--no-aot"] })
}

fn run_fixture_4state(file: &str, top: &str) -> Output {
    run_fixture_flags(file, top, &["--aot-4state"])
}

fn run_fixture_flags(file: &str, top: &str, flags: &[&str]) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_pca")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    command
        .arg("--no-cache")
        .arg("--no-color")
        .arg("run")
        .args(flags);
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

fn assert_passing(output: &Output, expected: &str) {
    let (stdout, stderr) = text(output);
    assert!(
        output.status.success()
            && stdout.contains(expected)
            && !stdout.contains("FAIL")
            && !stderr.contains("FAIL"),
        "fixture failed\n{stdout}{stderr}"
    );
}

fn markers(output: &Output) -> Vec<String> {
    let (stdout, stderr) = text(output);
    stdout
        .lines()
        .chain(stderr.lines())
        .filter(|line| line.contains("PASS ") || line.contains("[error]"))
        .map(str::to_string)
        .collect()
}

fn transcript(output: &Output) -> Vec<String> {
    let (stdout, _) = text(output);
    stdout
        .lines()
        .filter(|line| {
            !line.starts_with("hdlsim:")
                && !line.starts_with("when:")
                && !line.starts_with("examine:")
        })
        .map(str::to_string)
        .collect()
}

fn combined_transcript(output: &Output) -> Vec<String> {
    let (stdout, stderr) = text(output);
    stdout
        .lines()
        .chain(stderr.lines())
        .filter(|line| {
            !["hdlsim:", "when:", "examine:", "INFO", "WARN"]
                .iter()
                .any(|prefix| line.starts_with(*prefix))
        })
        .map(str::to_string)
        .collect()
}

#[test]
fn procedural_continuous_assigns_execute_through_aot() {
    for &(file, top, expected) in AOT_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_passing(&interpreted, expected);
        assert_passing(&compiled, expected);
        assert_eq!(markers(&interpreted), markers(&compiled), "fixture {file}");
        let (_, compiled_err) = text(&compiled);
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{compiled_err}"
        );
    }
}

#[test]
fn bit_select_pca_diagnostic_matches_interpreter_through_aot_4state() {
    let interpreted = run_fixture_flags(
        "select_fallback.v",
        "aot_pca_select_fallback",
        &["--no-aot", "--aot-4state"],
    );
    let compiled = run_fixture_4state("select_fallback.v", "aot_pca_select_fallback");
    assert_passing(&interpreted, "PASS pca select fallback");
    assert_passing(&compiled, "PASS pca select fallback");
    assert_eq!(markers(&interpreted), markers(&compiled));
    let (_, compiled_err) = text(&compiled);
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "bit-select PCA must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn net_partial_driver_overlay_matches_interpreter_through_aot_4state() {
    let file = "net_partial_driver_fallback.v";
    let top = "aot_pca_net_partial_driver_fallback";
    let interpreted = run_fixture_flags(file, top, &["--no-aot", "--aot-4state"]);
    let compiled = run_fixture_4state(file, top);
    assert_passing(&interpreted, "PASS pca net partial driver fallback");
    assert_passing(&compiled, "PASS pca net partial driver fallback");
    assert_eq!(transcript(&interpreted), transcript(&compiled));
    let (_, compiled_err) = text(&compiled);
    assert!(
        compiled_err.contains("AOT run") && !compiled_err.contains("falling back to interpreter"),
        "net partial-driver overlay must execute through AOT\n{compiled_err}"
    );
}

#[test]
fn dependent_rhs_forms_match_interpreter_through_aot_4state() {
    for (file, top, expected) in [
        (
            "continuous_fallback.v",
            "aot_pca_continuous_fallback",
            "PASS pca continuous fallback",
        ),
        (
            "feedback_fallback.v",
            "aot_pca_feedback_fallback",
            "PASS pca feedback fallback",
        ),
        (
            "call_width_fallback.v",
            "aot_pca_call_width_fallback",
            "PASS pca call width fallback",
        ),
        ("chain.v", "aot_pca_chain", "PASS pca chain"),
    ] {
        let interpreted = run_fixture_flags(file, top, &["--no-aot", "--aot-4state"]);
        let compiled = run_fixture_4state(file, top);
        assert_passing(&interpreted, expected);
        assert_passing(&compiled, expected);
        assert_eq!(transcript(&interpreted), transcript(&compiled), "{file}");
        let (_, compiled_err) = text(&compiled);
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "fixture {file} must execute through AOT\n{compiled_err}"
        );
    }
}

#[test]
fn net_force_overlay_matches_interpreter_through_aot() {
    let file = "net_force_fallback.v";
    let top = "aot_pca_net_force_fallback";
    for four_state in [false, true] {
        let (interpreted, compiled) = if four_state {
            (
                run_fixture_flags(file, top, &["--no-aot", "--aot-4state"]),
                run_fixture_4state(file, top),
            )
        } else {
            (run_fixture(file, top, false), run_fixture(file, top, true))
        };
        assert_passing(&interpreted, "PASS pca net force fallback");
        assert_passing(&compiled, "PASS pca net force fallback");
        assert_eq!(transcript(&interpreted), transcript(&compiled));
        let (_, compiled_err) = text(&compiled);
        assert!(
            compiled_err.contains("AOT run")
                && !compiled_err.contains("falling back to interpreter"),
            "net force overlay must execute through AOT\n{compiled_err}"
        );
    }
}

#[test]
fn inexact_procedural_continuous_assigns_use_interpreter_fallback() {
    for &(file, top, expected, diagnostic) in FALLBACK_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        assert_passing(&interpreted, expected);
        assert_passing(&compiled, expected);
        assert_eq!(markers(&interpreted), markers(&compiled), "fixture {file}");
        let (_, compiled_err) = text(&compiled);
        assert!(
            compiled_err.contains(diagnostic)
                && compiled_err.contains("falling back to interpreter")
                && !compiled_err.contains("AOT run"),
            "fixture {file} must fall back explicitly\n{compiled_err}"
        );
    }
}

#[test]
fn wrapped_volatile_pca_calls_match_interpreter_in_both_modes() {
    let file = "call_arg_fallback.v";
    let top = "aot_pca_call_arg_fallback";
    for four_state in [false, true] {
        let (interpreted, compiled) = if four_state {
            (
                run_fixture_flags(file, top, &["--no-aot", "--aot-4state"]),
                run_fixture_4state(file, top),
            )
        } else {
            (run_fixture(file, top, false), run_fixture(file, top, true))
        };
        assert_passing(&interpreted, "PASS pca call argument fallback");
        assert_passing(&compiled, "PASS pca call argument fallback");
        assert_eq!(transcript(&interpreted), transcript(&compiled));
        let (stdout, stderr) = text(&compiled);
        assert!(
            stdout.contains("active=")
                && stdout.contains("value=")
                && stdout.contains("following=")
                && stdout.contains("callee_active=")
                && stdout.contains("callee=")
                && stdout.contains("callee_following=")
                && stdout.contains("invert_active=")
                && stdout.contains("invert=")
                && stdout.contains("invert_following=")
                && stdout.contains("invert_callee_active=")
                && stdout.contains("invert_callee=")
                && stdout.contains("invert_callee_following=")
                && stdout.contains("xor_active=")
                && stdout.contains("xor=")
                && stdout.contains("xor_following=")
                && stdout.contains("xor_callee_active=")
                && stdout.contains("xor_callee=")
                && stdout.contains("xor_callee_following="),
            "{stdout}{stderr}"
        );
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back"),
            "wrapped volatile PCA must execute through AOT\n{stderr}"
        );
    }
}

const BITWISE_WRAPPER_LABELS: &str = concat!(
    "and or nand nor xnor callee_or callee_nand neg callee_neg\n",
    "top_not top_neg top_xor top_and arg_xor add callee_sub top_add top_sub\n",
    "pos callee_pos top_pos mul callee_mul top_mul div mod callee_div\n",
    "callee_mod top_div top_mod shl shr callee_shl callee_shr top_shl\n",
    "top_shr top_xor_two top_add_two top_mul_two callee_xor_two callee_add_two\n",
    "callee_mul_two top_nested_xor callee_nested_xor callee_nested_add callee_nested_shl\n",
    "forward_add reverse_add\n",
    "forward_sub reverse_sub\n",
    "two_sub two_sub_reverse pair_nested forward_nested triple_tree quad_tree\n",
    "red_and red_or red_xor red_nand red_nor red_xnor callee_red_xor\n",
    "nested_red_nor red64 nested_red_xor_bit top_red_and top_red_or top_red_xor\n",
    "top_red_nand top_red_nor top_red_xnor top_red_bit top_red_pow top_red_range\n",
    "top_red_two\n",
    "logical_not callee_logical_not nested_logical_not logical_not_bit logical_not64\n",
    "top_logical_not top_logical_not_bit top_logical_not_pow top_logical_not_range\n",
    "top_logical_not_two top_logical_not_reduction\n",
    "eq ne eq_strict ne_strict callee_eq pair_ne nested_eq eq64\n",
    "top_eq_literal top_ne_literal_left top_eq_two top_eq_bit top_eq_range\n",
    "lt le gt ge callee_lt pair_ge nested_le ordering64 signed_lt\n",
    "top_lt_literal top_ge_literal_left top_lt_two top_lt_bit top_lt_range\n",
);

#[test]
fn bitwise_volatile_wrappers_match_interpreter_in_both_modes() {
    let file = "bitwise_wrapper.v";
    let top = "aot_pca_bitwise_wrapper";
    for four_state in [false, true] {
        let (interpreted, compiled) = if four_state {
            (
                run_fixture_flags(file, top, &["--no-aot", "--aot-4state"]),
                run_fixture_4state(file, top),
            )
        } else {
            (run_fixture(file, top, false), run_fixture(file, top, true))
        };
        assert_passing(&interpreted, "PASS pca bitwise wrapper");
        assert_passing(&compiled, "PASS pca bitwise wrapper");
        assert_eq!(transcript(&interpreted), transcript(&compiled));
        let (stdout, stderr) = text(&compiled);
        for label in BITWISE_WRAPPER_LABELS.split_whitespace() {
            assert!(
                stdout.contains(&format!("{label}_active="))
                    && stdout.contains(&format!("{label}="))
                    && stdout.contains(&format!("{label}_following=")),
                "missing {label} transcript\n{stdout}{stderr}"
            );
        }
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back"),
            "bitwise volatile wrappers must execute through AOT\n{stderr}"
        );
    }
}

const ARG_TREE_OPERATOR_LABELS: &str = concat!(
    "arg_div arg_mod arg_shl arg_shr arg_pos arg_not arg_neg\n",
    "sar_zero sar_one sar_seven sar_eight sar_64 sar_big sar_signed\n",
    "tree_top tree_callee tree_nested tree_pair tree_triple tree_nested_64\n",
    "wide63 wide64 wide65 wide127 sign63 sign64 sign65\n",
    "pow_zero pow_one pow_two pow_big callee_pow nested_pow signed_pow\n",
    "top_pow pow64_two pow64_huge top64_pow top_huge_pow\n",
    "top_shl_two top_shr_two callee_shl callee_shr callee_nested_shr\n",
    "callee_shl64 callee_shr64\n",
);

#[test]
fn argument_tree_operators_match_interpreter_in_both_modes() {
    let file = "arg_tree_operators.v";
    let top = "aot_pca_arg_tree_operators";
    for four_state in [false, true] {
        let (interpreted, compiled) = if four_state {
            (
                run_fixture_flags(file, top, &["--no-aot", "--aot-4state"]),
                run_fixture_4state(file, top),
            )
        } else {
            (run_fixture(file, top, false), run_fixture(file, top, true))
        };
        assert_passing(&interpreted, "PASS pca arg tree operators");
        assert_passing(&compiled, "PASS pca arg tree operators");
        assert_eq!(transcript(&interpreted), transcript(&compiled));
        let (stdout, stderr) = text(&compiled);
        for label in ARG_TREE_OPERATOR_LABELS.split_whitespace() {
            assert!(
                stdout.contains(&format!("{label}_active="))
                    && stdout.contains(&format!("{label}="))
                    && stdout.contains(&format!("{label}_following=")),
                "missing {label} transcript\n{stdout}{stderr}"
            );
        }
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back"),
            "argument tree operators must execute through AOT\n{stderr}"
        );
    }
}

#[test]
fn invalid_volatile_ranges_match_interpreter_in_both_modes() {
    let file = "direct_random_invalid_range.v";
    let top = "aot_pca_direct_random_invalid_range";
    for four_state in [false, true] {
        let (interpreted, compiled) = if four_state {
            (
                run_fixture_flags(file, top, &["--no-aot", "--aot-4state"]),
                run_fixture_4state(file, top),
            )
        } else {
            (run_fixture(file, top, false), run_fixture(file, top, true))
        };
        assert_passing(&interpreted, "PASS pca direct random invalid range");
        assert_passing(&compiled, "PASS pca direct random invalid range");
        assert_eq!(transcript(&interpreted), transcript(&compiled));
        let (stdout, stderr) = text(&compiled);
        assert!(
            stdout.contains("a=xxxxxxxx")
                && stdout.contains("active=xxxxxxxx")
                && stdout.contains("wide=")
                && stdout.contains("identity_active=")
                && stdout.contains("identity=")
                && stdout.contains("invert_active=")
                && stdout.contains("invert=")
                && stdout.contains("chain_active=")
                && stdout.contains("chain=")
                && stdout.contains("wide_chain_active=")
                && stdout.contains("wide_chain=")
                && stdout.contains("not_active=")
                && stdout.contains("not=")
                && stdout.contains("following="),
            "{stdout}{stderr}"
        );
        if four_state {
            assert!(
                stderr.contains("AOT run") && !stderr.contains("falling back"),
                "invalid volatile ranges must execute through 4-state AOT\n{stderr}"
            );
        } else {
            assert!(
                stderr.contains("procedural continuous assignment RHS")
                    && stderr.contains("falling back to interpreter")
                    && !stderr.contains("AOT run"),
                "invalid volatile ranges must retain the default fallback\n{stderr}"
            );
        }
    }
}

#[test]
fn direct_volatile_pca_matches_interpreter_in_both_modes() {
    let file = "direct_random.v";
    let top = "aot_pca_direct_random";
    for four_state in [false, true] {
        let (interpreted, compiled) = if four_state {
            (
                run_fixture_flags(file, top, &["--no-aot", "--aot-4state"]),
                run_fixture_4state(file, top),
            )
        } else {
            (run_fixture(file, top, false), run_fixture(file, top, true))
        };
        assert_passing(&interpreted, "PASS pca direct random");
        assert_passing(&compiled, "PASS pca direct random");
        assert_eq!(transcript(&interpreted), transcript(&compiled));
        let (stdout, stderr) = text(&compiled);
        assert!(
            stdout.contains("random=") && stdout.contains("range="),
            "{stdout}{stderr}"
        );
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back"),
            "direct volatile PCA must execute through AOT\n{stderr}"
        );
    }
}

#[test]
fn direct_volatile_pca_loop_matches_interpreter_in_both_modes() {
    let (file, top) = DIRECT_LOOP_CASE;
    for four_state in [false, true] {
        let (interpreted, compiled) = if four_state {
            (
                run_fixture_flags(file, top, &["--no-aot", "--aot-4state"]),
                run_fixture_4state(file, top),
            )
        } else {
            (run_fixture(file, top, false), run_fixture(file, top, true))
        };
        assert_eq!(interpreted.status.code(), Some(1));
        assert_eq!(compiled.status.code(), Some(1));
        assert_eq!(
            combined_transcript(&interpreted),
            combined_transcript(&compiled)
        );
        let (stdout, stderr) = text(&compiled);
        assert!(stdout.contains("combinational loop detected at t=1ns"));
        assert!(stderr.contains("note: hdlsim"));
        assert!(!stdout.contains("unreachable"));
        assert!(
            stderr.contains("AOT run") && !stderr.contains("falling back"),
            "direct volatile loop must execute through AOT\n{stderr}"
        );
    }
}
