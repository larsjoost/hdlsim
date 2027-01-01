//! `$random`/`$urandom`/`$clog2` AOT support: the generated Sim embeds the
//! same xorshift64* stream as the kernel (hdl-sim `sim/rng.rs`), so draws
//! match the interpreter bit-for-bit. `$clog2` generates inline ceiling-log2
//! code matching `hdl_ir::math_real::clog2_ceil`. The RNG state is a
//! `Cell<u64>` so `$random` works inside `&self` function bodies too.

use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str, &str)] = &[
    ("basic.v", "aot_random_basic", "PASS random basic"),
    ("expr.v", "aot_random_expr", "PASS random expr"),
    ("clog2.v", "aot_clog2_basic", "PASS clog2 basic"),
    (
        "urandom_range.v",
        "aot_urandom_range_basic",
        "PASS urandom_range basic",
    ),
    (
        "func_fallback.v",
        "aot_random_func_fallback",
        "PASS random func fallback",
    ),
];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    run_fixture_flags(file, top, if aot { &[] } else { &["--no-aot"] })
}

fn run_fixture_flags(file: &str, top: &str, flags: &[&str]) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_random")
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

fn run_seeded_fixture(file: &str, top: &str, seed: u64, four_state: bool, aot: bool) -> Output {
    let seed = seed.to_string();
    let mut flags = vec!["--seed", seed.as_str()];
    if !aot {
        flags.push("--no-aot");
    }
    if four_state {
        flags.push("--aot-4state");
    }
    run_fixture_flags(file, top, &flags)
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
        .map(str::to_string)
        .collect()
}

#[test]
fn random_matches_interpreter_through_aot() {
    for &(file, top, pass) in PASS_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, interpreted_err) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success() && interpreted_out.contains(pass),
            "interpreter must pass {file}\n{interpreted_out}{interpreted_err}"
        );
        assert!(
            compiled.status.success() && compiled_out.contains(pass),
            "AOT must pass {file}\n{compiled_out}{compiled_err}"
        );
        assert_eq!(
            transcript(&interpreted),
            transcript(&compiled),
            "{file}: AOT transcript must match interpreter bit-for-bit"
        );
        assert!(
            compiled_err.contains("AOT run") && !compiled_err.contains("falling back"),
            "{file}: must execute through AOT\n{compiled_err}"
        );
    }
}

#[test]
fn explicit_seed_matches_interpreter_in_both_modes() {
    for four_state in [false, true] {
        for seed in [0, 1, 2, 3, 42] {
            let interpreted =
                run_seeded_fixture("basic.v", "aot_random_basic", seed, four_state, false);
            let compiled =
                run_seeded_fixture("basic.v", "aot_random_basic", seed, four_state, true);
            let (interpreted_out, interpreted_err) = text(&interpreted);
            let (compiled_out, compiled_err) = text(&compiled);
            assert!(
                interpreted.status.success() && compiled.status.success(),
                "seed={seed} four_state={four_state}\n{interpreted_out}{interpreted_err}{compiled_out}{compiled_err}"
            );
            assert_eq!(
                transcript(&interpreted),
                transcript(&compiled),
                "seed={seed} four_state={four_state}"
            );
            assert!(
                compiled_err.contains("AOT run") && !compiled_err.contains("falling back"),
                "seed={seed} four_state={four_state}\n{compiled_err}"
            );
        }
    }
}
