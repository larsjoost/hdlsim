//! Regression tests for `hdlsim run --optimise`: pruning of unread signals
//! and dead processes from the elaborated design (so the kernel schedules
//! less state), the exception for watched names, and `--optimise-verbose`
//! printing exactly what was removed.

use std::path::PathBuf;
use std::process::{Command, Output};

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{}", name))
}

/// One `run` of the optimise_tb fixture with extra args.
fn run(args: &[&str]) -> Output {
    hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "optimise_tb",
            "--max-time",
            "1us",
        ])
        .args(args)
        .arg(fixture("optimise_tb.vhd"))
        .output()
        .expect("runs")
}

/// `--optimise` must not change observable results: identical stdout and a
/// successful exit, plus the summary line on stderr naming the pruning.
#[test]
fn optimise_matches_plain_run_output() {
    let plain = run(&[]);
    let opt = run(&["--optimise"]);
    let plain_err = String::from_utf8_lossy(&plain.stderr);
    let opt_err = String::from_utf8_lossy(&opt.stderr);
    assert!(plain.status.success(), "plain run failed:\n{plain_err}");
    assert!(opt.status.success(), "optimise run failed:\n{opt_err}");
    // The stop line's "(N signals, M processes)" count legitimately differs
    // (that is the pruning); everything else must be byte-identical.
    let strip_counts = |o: &Output| -> String {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| !l.starts_with("hdlsim: simulation stopped"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(
        strip_counts(&plain),
        strip_counts(&opt),
        "stdout differs with --optimise"
    );
    assert!(opt_err.contains("done q=") == plain_err.contains("done q="));
    assert!(
        opt_err.contains("hdlsim: optimise: removed 3 signal(s), 1 process(es), 0 assign(s)"),
        "{opt_err}"
    );
}

/// `--optimise-verbose` prints every removed signal/process, and nothing
/// that survived.
#[test]
fn optimise_verbose_lists_what_is_removed() {
    let out = run(&["--optimise", "--optimise-verbose"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "run failed:\n{stderr}");
    assert!(
        stderr.contains("hdlsim: optimise: removed signal dead"),
        "{stderr}"
    );
    assert!(
        stderr.contains("hdlsim: optimise: removed signal unused"),
        "{stderr}"
    );
    assert!(
        stderr.contains("hdlsim: optimise: removed process dead_mon"),
        "{stderr}"
    );
    assert!(!stderr.contains("removed signal q"), "{stderr}");
    assert!(!stderr.contains("removed signal clk"), "{stderr}");
    assert!(!stderr.contains("removed process main"), "{stderr}");
}

/// A watched name survives pruning: `--list-signals` on the optimised
/// design lists `probe_me` only when it is watched, and a full run with
/// `--watch probe_me` arms without the "no signal matched" error.
#[test]
fn optimise_keeps_watched_signals() {
    let out = run(&["--optimise", "--list-signals"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "run failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!stdout.lines().any(|l| l == "probe_me"), "{stdout}");

    let out = run(&["--optimise", "--list-signals", "--watch", "probe_me"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "run failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.lines().any(|l| l == "probe_me"), "{stdout}");

    let out = run(&["--optimise", "--watch", "probe_me"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "run failed:\n{stderr}");
    assert!(stderr.contains("watch: 1 signal(s)"), "{stderr}");
}

/// A process watched by name survives pruning (a name matching no signal
/// watches the process, like `--watch`).
#[test]
fn optimise_keeps_watched_process() {
    let out = run(&["--optimise", "--optimise-verbose", "--watch", "dead_mon"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "run failed:\n{stderr}");
    assert!(
        stderr.contains("watch: 0 signal(s), 1 process(es)"),
        "{stderr}"
    );
    assert!(!stderr.contains("removed process dead_mon"), "{stderr}");
    assert!(!stderr.contains("removed signal dead"), "{stderr}");
}
