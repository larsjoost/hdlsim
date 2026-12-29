//! `$random`/`$urandom`/`$clog2` AOT support: the generated Sim embeds the
//! same xorshift64* stream as the kernel (hdl-sim `sim/rng.rs`), so draws
//! match the interpreter bit-for-bit. `$clog2` generates inline ceiling-log2
//! code matching `hdl_ir::math_real::clog2_ceil`. Function bodies are `&self`
//! methods and cannot mutate the RNG state, so `$random` inside a function
//! body keeps its interpreter fallback.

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
];

const FALLBACK_CASES: &[(&str, &str, &str, &str)] = &[(
    "func_fallback.v",
    "aot_random_func_fallback",
    "PASS random func fallback",
    "no resolvable callee 'random'",
)];

fn run_fixture(file: &str, top: &str, aot: bool) -> Output {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/aot_random")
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
fn random_in_function_body_falls_back() {
    for &(file, top, pass, diagnostic) in FALLBACK_CASES {
        let interpreted = run_fixture(file, top, false);
        let compiled = run_fixture(file, top, true);
        let (interpreted_out, _) = text(&interpreted);
        let (compiled_out, compiled_err) = text(&compiled);
        assert!(
            interpreted.status.success() && interpreted_out.contains(pass),
            "interpreter must pass {file}\n{interpreted_out}"
        );
        assert!(
            compiled.status.success() && compiled_out.contains(pass),
            "fallback must still pass {file}\n{compiled_out}{compiled_err}"
        );
        assert_eq!(
            transcript(&interpreted),
            transcript(&compiled),
            "{file}: fallback transcript must match interpreter"
        );
        assert!(
            compiled_err.contains(diagnostic) && compiled_err.contains("falling back"),
            "{file}: must fall back with '{diagnostic}'\n{compiled_err}"
        );
    }
}
