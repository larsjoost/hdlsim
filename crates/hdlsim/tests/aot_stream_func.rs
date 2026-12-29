//! Streaming operator (`{<<{...}}`) in function bodies: the funcall
//! `expr_ok` admits `Expr::Stream` when the width is statically divisible
//! by the slice (same exactness rule as the process-level
//! `stream::check_exact`). The codegen is shared with the process level
//! (`gen_stream` → `self.hdl_stream`), which takes `&self` and therefore
//! works inside `&self` function methods.

use std::path::PathBuf;
use std::process::{Command, Output};

const PASS_CASES: &[(&str, &str, &str)] = &[(
    "stream_func.v",
    "aot_stream_func_basic",
    "PASS stream func basic",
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
fn stream_in_function_matches_interpreter_through_aot() {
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
