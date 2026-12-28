//! Regression tests for `--watch`: the kernel-side signal-change watch.
//! The watch prints one line per change of the watched signals (with sim
//! time, delta number, old->new value, and the driving process), an
//! x-only mode that shows only transitions into metavarues,
//! per-timestamp snapshots, and a line cap so a runaway design cannot
//! flood the log. Options are CLI flags, so typos fail loudly: an
//! unmatched signal name is a hard error before the run starts.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{}", name))
}

/// Default mode: every change of a watched signal prints with time,
/// delta, old->new values, and the driver origin.
#[test]
fn watch_prints_each_change_with_time_value_and_driver() {
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", "watch_tb", "--watch", "q"])
        .arg(fixture("watch_tb.vhd"))
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "run failed:\n{stderr}");
    assert!(stderr.contains("watch: 1 signal(s)"), "{stderr}");
    // The three changes: 0000->0001, 0001->"xxxx", "xxxx"->0001.
    assert!(stderr.contains("0b0000->0b0001"), "{stderr}");
    assert!(stderr.contains("0b0001->\"xxxx\""), "{stderr}");
    assert!(stderr.contains("\"xxxx\"->0b0001"), "{stderr}");
    // Driver attribution: the single process of the testbench.
    assert!(stderr.contains("driver="), "{stderr}");
    assert!(stderr.contains("watch_tb.vhd:"), "{stderr}");
    // Timestamps land in the lines.
    assert!(stderr.contains("watch t=10ns"), "{stderr}");
}

/// Element writes on a memory-backed (array-of-vector) signal: they bypass
/// `set_sig`, so the whole-signal watch hook must not be the only reporter.
/// The line is `name(k) old->new`, and the `--watch-deltas` snapshot reads
/// the whole-value view (element 0 at the MSB end, like `Value::concat`).
#[test]
fn watch_prints_mem_element_writes_and_snapshot_reads_whole_value() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_mem_tb",
            "--watch",
            "done_i",
            "--watch-deltas",
        ])
        .arg(fixture("watch_mem_tb.vhd"))
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "run failed:\n{stderr}");
    assert!(stderr.contains("watch: 1 signal(s)"), "{stderr}");
    // The two element writes print the WHOLE array around the changed
    // element (element index kept as attribution): 3 one-bit elements,
    // element 0 most significant.
    assert!(stderr.contains("done_i(1) 0b000->0b010"), "{stderr}");
    assert!(stderr.contains("done_i(0) 0b010->0b110"), "{stderr}");
    // Snapshot at t=10ns: element 1 set, elements 0/2 clear (MSB-first
    // packing → 0b010); at t=20ns element 0 is set too (0b110).
    let snap = stderr
        .lines()
        .find(|l| l.starts_with("watch-snap t=10ns"))
        .expect("t=10ns snapshot line");
    assert!(snap.contains("done_i=0b010"), "{snap}");
    let snap = stderr
        .lines()
        .find(|l| l.starts_with("watch-snap t=20ns"))
        .expect("t=20ns snapshot line");
    assert!(snap.contains("done_i=0b110"), "{snap}");
}

/// Element writes on an enumeration-indexed array attribute the changed
/// element by the index type's literal (`flag_i(u_beta)`), not the flat
/// integer position — the position is unreadable without the enum
/// declaration in hand. A numeric-indexed control keeps the integer.
#[test]
fn watch_enum_indexed_element_writes_render_the_literal() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_enum_tb",
            "--watch",
            "flag_i,vec_i",
        ])
        .arg(fixture("watch_enum_tb.vhd"))
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "run failed:\n{stderr}");
    // The enum-indexed writes render their literals.
    assert!(stderr.contains("flag_i(u_beta)"), "{stderr}");
    assert!(stderr.contains("flag_i(u_eps)"), "{stderr}");
    assert!(!stderr.contains("flag_i(1)"), "{stderr}");
    // The numeric-indexed control keeps the integer.
    assert!(stderr.contains("vec_i(2)"), "{stderr}");
}

/// A name that matches nothing is a hard error before the run starts —
/// the CLI flag must not fail silently the way an environment variable
/// would.
#[test]
fn watch_rejects_unmatched_names_with_a_clear_error() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_tb",
            "--watch",
            "q,no_such_signal",
        ])
        .arg(fixture("watch_tb.vhd"))
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "typo in --watch must fail the run, got success:\n{stderr}"
    );
    assert!(
        stderr.contains("--watch: no signal or process matched no_such_signal"),
        "{stderr}"
    );
    // The run must not have started: no watch lines were printed.
    assert!(!stderr.contains("watch t="), "{stderr}");
}

/// x-only mode: transitions into metavarues print, clean changes do not.
#[test]
fn watch_x_only_shows_only_metavalue_transitions() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_tb",
            "--watch",
            "q",
            "--watch-x",
        ])
        .arg(fixture("watch_tb.vhd"))
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(stderr.contains("0b0001->\"xxxx\""), "{stderr}");
    assert!(!stderr.contains("0b0000->0b0001"), "{stderr}");
    assert!(!stderr.contains("\"xxxx\"->0b0001"), "{stderr}");
}

/// Snapshot mode: settled values of all watched signals per timestamp,
/// including signals that did not change in that timestamp.
#[test]
fn watch_snapshots_print_settled_values_per_timestamp() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_tb",
            "--watch",
            "q,a",
            "--watch-deltas",
        ])
        .arg(fixture("watch_tb.vhd"))
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(stderr.contains("watch-snap"), "{stderr}");
    // At t=10ns the settled state is q="xxxx", a unchanged (0b0001).
    assert!(stderr.contains("watch-snap t=10ns"), "{stderr}");
    let snap = stderr
        .lines()
        .find(|l| l.starts_with("watch-snap t=10ns"))
        .expect("t=10ns snapshot line");
    assert!(snap.contains("q=\"xxxx\""), "{snap}");
    assert!(snap.contains("a=0b0001"), "{snap}");
}

/// The line cap stops a flood: once the budget is exhausted, a one-time
/// notice prints and further lines are suppressed.
#[test]
fn watch_line_cap_suppresses_after_the_budget() {
    let mut child = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_tb",
            "--watch",
            "q,a",
            "--watch-max",
            "2",
        ])
        .arg(fixture("watch_tb.vhd"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawns");

    // Bounded wait: a regression that wedges the kernel must fail this
    // test loudly instead of hanging the suite.
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        match child.try_wait().expect("poll child") {
            Some(_) => break,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                panic!("watch run did not terminate");
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let mut stderr = String::new();
    if let Some(mut p) = child.stderr.take() {
        let _ = p.read_to_string(&mut stderr);
    }
    assert!(stderr.contains("watch: line cap (2) reached"), "{stderr}");
    let watch_lines = stderr.lines().filter(|l| l.starts_with("watch ")).count();
    assert_eq!(watch_lines, 2, "cap must hold, got:\n{stderr}");
}

// ---- signal name discovery ----------------------------------------------------
//
// Finding the exact name to watch in a design with tens of thousands of
// signals: --list-signals prints (optionally filtered) names after
// elaboration and exits, and an unmatched --watch name gets rustc-style
// suggestions instead of a bare error.

/// `--list-signals`: all hierarchical names, sorted, one per line on
/// stdout, count on stderr, exit 0 — and no simulation (the fixture's
/// drive process never runs, so no watch/PASS lines appear).
#[test]
fn list_signals_prints_all_hierarchical_names_and_exits() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_hier_tb",
            "--list-signals",
        ])
        .arg(fixture("watch_hier_tb.vhd"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "run failed:\n{stderr}");
    let names: Vec<&str> = stdout.lines().collect();
    assert_eq!(names, vec!["clk", "dut.cnt", "dut.tick", "en"], "{stdout}");
    assert!(stderr.contains("hdlsim: 4 signal(s)"), "{stderr}");
    // A query, not a run: nothing simulated.
    assert!(!stdout.contains("PASS") && !stderr.contains("simulation stopped"));
}

/// `--list-signals=PATTERN`: case-insensitive substring filter.
#[test]
fn list_signals_filters_by_substring() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_hier_tb",
            "--list-signals=CNT",
        ])
        .arg(fixture("watch_hier_tb.vhd"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "run failed:\n{stderr}");
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        vec!["dut.cnt"],
        "{stdout}"
    );
    assert!(stderr.contains("1 signal(s) matching 'CNT'"), "{stderr}");
}

/// A typo'd --watch name suggests the real signal (edit distance).
#[test]
fn watch_typo_suggests_similar_name() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_hier_tb",
            "--watch",
            "cmt",
        ])
        .arg(fixture("watch_hier_tb.vhd"))
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "typo'd name must fail:\n{stderr}");
    assert!(
        stderr.contains("--watch: no signal or process matched cmt"),
        "{stderr}"
    );
    assert!(stderr.contains("did you mean 'dut.cnt'"), "{stderr}");
}

/// An unmatched hierarchical name with an existing trailing component
/// points at the count of signals sharing it, with the exact
/// --list-signals call to enumerate them.
#[test]
fn watch_wrong_instance_suggests_component_count() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_hier_tb",
            "--watch",
            "inst.cnt",
        ])
        .arg(fixture("watch_hier_tb.vhd"))
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "bad path must fail:\n{stderr}");
    assert!(stderr.contains("did you mean 'dut.cnt'"), "{stderr}");
    assert!(
        stderr.contains("1 signal(s) end in '.cnt' — run with --list-signals=cnt to list them"),
        "{stderr}"
    );
}

/// A name matching nothing at all gets the generic pointer to
/// --list-signals instead of silence.
#[test]
fn watch_unmatchable_suggests_listing() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_hier_tb",
            "--watch",
            "zzzz",
        ])
        .arg(fixture("watch_hier_tb.vhd"))
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "bad name must fail:\n{stderr}");
    assert!(
        stderr.contains("note: run with --list-signals to print all signal names"),
        "{stderr}"
    );
}

/// An unqualified name that exactly matches a top-level signal arms that
/// signal only — the instance's internal signal of the same name one level
/// down must not be picked up by the suffix fallback.
#[test]
fn watch_exact_name_wins_over_lower_level_same_name() {
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "watch_shadow_tb",
            "--watch",
            "done",
            "--max-time",
            "40ns",
        ])
        .arg(fixture("watch_shadow_tb.vhd"))
        .output()
        .expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "run failed:\n{stderr}");
    assert!(stderr.contains("watch: 1 signal(s)"), "{stderr}");
    assert!(stderr.contains("[done]"), "{stderr}");
    assert!(!stderr.contains("shadow_probe"), "{stderr}");
}
