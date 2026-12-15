//! Real-world corpus simulation tests: standalone third-party VHDL testbenches
//! from `tests/corpus/` are elaborated and simulated (not just parsed/lowered
//! like `corpus.rs`), catching simulation-time bugs in real-world code.
//!
//! Discovery: scan `corpus/vhdl/` for files that declare a testbench entity
//! (name contains `tb` or `_tb` or is `tb`), use `std.env`/`assert severity`,
//! and do NOT reference vunit/osvvm/vpi/vhpi/vital frameworks. Each unique
//! entity name is elaborated from the whole `vhdl/` group compiled as one
//! `work` library, then simulated with a bounded time limit.
//!
//! Per-testbench status is tracked in `corpus/expected_sim.json`:
//!   "pass"    = simulated to completion (Finish/Stop) with no TestFailed
//!   "fail"    = TestFailed event or elaboration error
//!   "timeout" = hit the max-time bound without Finish/Stop
//!   "skip"    = not yet attempted (framework-dependent, ambiguous name, …)
//! Regenerate with `HDLSIM_UPDATE_CORPUS_SIM_EXPECTED=1 cargo test -p hdlsim
//! --test corpus_sim -- --ignored`.

use hdl_ir::elab;
use hdl_lib::LibraryManager;
use hdl_sim::{MessageSeverity, Observer, SimEvent, Simulator};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/corpus")
}

fn rel_path(f: &Path) -> String {
    f.strip_prefix(corpus_dir())
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

fn is_source_file(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("vhd") | Some("vhdl")
    )
}

/// Extract entity names declared in a VHDL source file, preserving original
/// case (the IR stores module names with the source's case). Matches
/// case-insensitive `entity <name> is` / `entity <name>` at line start.
fn entity_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        let lower = trimmed.to_lowercase();
        if let Some(_rest) = lower.strip_prefix("entity ") {
            let orig_rest = &trimmed["entity ".len()..];
            let name: String = orig_rest
                .trim()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                names.push(name);
            }
        }
    }
    names
}

/// A discovered testbench: the file that declares it and its entity name.
struct TbInfo {
    file: PathBuf,
    entity: String,
}

/// Framework markers that disqualify a testbench from standalone simulation.
const FRAMEWORK_MARKERS: &[&str] = &["vunit", "osvvm", "vpi", "vhpi", "vital"];

/// Discover standalone testbenches in `corpus/vhdl/`: files whose entity name
/// looks like a testbench, that reference `std.env`/`assert severity`, and do
/// not reference any verification framework. Returns one entry per unique
/// entity name (first file wins on collision).
fn discover_testbenches() -> Vec<TbInfo> {
    let dir = corpus_dir().join("vhdl");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file() && is_source_file(p))
        .collect();
    files.sort();

    let mut seen_entities: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        let lower = text.to_lowercase();
        // Must have a self-checking signal: std.env or assert/report severity.
        if !lower.contains("std.env") && !lower.contains("severity") {
            continue;
        }
        // Must not reference a verification framework.
        if FRAMEWORK_MARKERS.iter().any(|m| lower.contains(m)) {
            continue;
        }
        for entity in entity_names(&text) {
            let el = entity.to_lowercase();
            let is_tb = el == "tb" || el.starts_with("tb_") || el.ends_with("_tb");
            if !is_tb {
                continue;
            }
            if seen_entities.insert(el) {
                out.push(TbInfo {
                    file: f.clone(),
                    entity,
                });
            }
        }
    }
    out.sort_by(|a, b| a.entity.cmp(&b.entity));
    out
}

/// Observer that captures messages and test failures.
struct Collector {
    messages: Arc<Mutex<Vec<String>>>,
    failures: Arc<Mutex<Vec<String>>>,
    finished: Arc<Mutex<bool>>,
    stopped: Arc<Mutex<bool>>,
}

impl Observer for Collector {
    fn on_event(&mut self, ev: &SimEvent) {
        match ev {
            SimEvent::Message { text, severity, .. } => {
                if matches!(
                    severity,
                    Some(MessageSeverity::Error) | Some(MessageSeverity::Failure)
                ) {
                    self.failures.lock().unwrap().push(text.clone());
                }
                self.messages.lock().unwrap().push(text.clone());
            }
            SimEvent::TestFailed { text, .. } => {
                self.failures.lock().unwrap().push(text.clone());
            }
            SimEvent::Finish { .. } => {
                *self.finished.lock().unwrap() = true;
            }
            SimEvent::Stop { .. } => {
                *self.stopped.lock().unwrap() = true;
            }
            _ => {}
        }
    }
}

/// Compile the whole `vhdl/` corpus group as one `work` library (same library
/// registration as `corpus.rs`), returning the manager with the design loaded.
fn compile_vhdl_group() -> (LibraryManager, hdl_ir::Design) {
    let dir = corpus_dir().join("vhdl");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file() && is_source_file(p))
        .collect();
    files.sort();
    let mut mgr = LibraryManager::new();
    mgr.add_library_dir("neorv32", &dir);
    mgr.add_library_dir("unisim", &dir);
    mgr.add_library_dir("work", &dir);
    mgr.add_library_dir("ieee_dummy", &corpus_dir().join("vhdl-ieee-dummy"));
    let mut design = hdl_ir::Design::default();
    mgr.compile_files(&mut design, &files);
    (mgr, design)
}

/// Default max simulation time in femtoseconds (10 us).
const MAX_TIME_FS: u64 = 10_000_000_000;

/// Simulate one testbench entity from an already-compiled design. The entity
/// name is matched case-insensitively against compiled module names (VHDL is
/// case-insensitive but the IR preserves source case).
/// Returns ("pass" | "fail" | "timeout", detail_message).
fn simulate_tb(
    mgr: &mut LibraryManager,
    design: &mut hdl_ir::Design,
    entity: &str,
) -> (String, String) {
    let top = design
        .modules
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case(entity))
        .map(|m| m.name.clone())
        .unwrap_or_else(|| entity.to_string());
    let flat = match elab::elaborate_with(design, &top, mgr) {
        Ok(f) => f,
        Err(e) => return ("fail".to_string(), format!("elab error: {e}")),
    };
    let mut sim = Simulator::new(flat);
    let messages = Arc::new(Mutex::new(Vec::new()));
    let failures = Arc::new(Mutex::new(Vec::new()));
    let finished = Arc::new(Mutex::new(false));
    let stopped = Arc::new(Mutex::new(false));
    sim.add_observer(Box::new(Collector {
        messages: messages.clone(),
        failures: failures.clone(),
        finished: finished.clone(),
        stopped: stopped.clone(),
    }));
    sim.run(MAX_TIME_FS);

    let fails = failures.lock().unwrap();
    if !fails.is_empty() {
        return (
            "fail".to_string(),
            format!("{} failure(s), first: {}", fails.len(), fails[0]),
        );
    }
    drop(fails);
    // Check stop_reason: std.env.stop/finish sets a stop cause even when no
    // SimEvent::Stop/Finish was emitted (the latch-gate path skips the event).
    let stop_reason = sim.stop_reason();
    let fin = *finished.lock().unwrap();
    let stp = *stopped.lock().unwrap();
    let status = if fin || stp || stop_reason.is_some() {
        "pass".to_string()
    } else {
        "timeout".to_string()
    };
    let detail = messages.lock().unwrap().join("\n");
    let detail = if detail.len() > 500 {
        format!("{}…", &detail[..500])
    } else {
        detail
    };
    (status, detail)
}

/// Run on a thread with a large stack (parse+lower+sim recurse deeply).
fn run_with_big_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(512 * 1024 * 1024)
        .spawn(f)
        .unwrap();
    if let Err(e) = handle.join() {
        std::panic::resume_unwind(e);
    }
}

/// Status ranking for the ratchet: pass > timeout > fail > skip.
fn rank(status: &str) -> u8 {
    match status {
        "pass" => 4,
        "timeout" => 3,
        "fail" => 2,
        "skip" => 1,
        _ => 0,
    }
}

#[test]
#[ignore = "long: simulates hundreds of third-party testbenches; the release CI corpus-sim job runs it via `cargo test --test corpus_sim -- --ignored`"]
fn corpus_sim_testbenches_meet_recorded_status() {
    run_with_big_stack(|| {
        let tbs = discover_testbenches();
        eprintln!("corpus_sim: {} testbenches discovered", tbs.len());
        assert!(!tbs.is_empty(), "no testbenches discovered");

        let (mut mgr, mut design) = compile_vhdl_group();
        let compile_errors = mgr
            .diags()
            .items
            .iter()
            .filter(|d| d.severity == hdl_syntax::diagnostic::Severity::Error)
            .count();
        eprintln!("corpus_sim: group compiled with {compile_errors} error(s)");

        let mut actual: HashMap<String, String> = HashMap::new();
        let total = tbs.len();
        for (n, tb) in tbs.iter().enumerate() {
            if n % 25 == 0 || n + 1 == total {
                eprintln!(
                    "corpus_sim: [{}/{}] entity '{}' ({})",
                    n + 1,
                    total,
                    tb.entity,
                    rel_path(&tb.file)
                );
            }
            let (status, detail) = simulate_tb(&mut mgr, &mut design, &tb.entity);
            if status == "fail" && !detail.is_empty() {
                eprintln!("  → fail: {}", detail.lines().next().unwrap_or(""));
            }
            actual.insert(rel_path(&tb.file), status);
        }

        let expected_path = corpus_dir().join("expected_sim.json");
        if std::env::var_os("HDLSIM_UPDATE_CORPUS_SIM_EXPECTED").is_some() {
            write_sim_snapshot(&actual, &expected_path);
            return;
        }
        compare_sim_with_expected(&actual, &expected_path);
    });
}

fn write_sim_snapshot(actual: &HashMap<String, String>, path: &Path) {
    let mut entries: Vec<(&String, &String)> = actual.iter().collect();
    entries.sort();
    let obj: serde_json::Value = serde_json::Value::Object(
        entries
            .into_iter()
            .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
            .collect(),
    );
    std::fs::write(
        path,
        format!("{}\n", serde_json::to_string_pretty(&obj).unwrap()),
    )
    .unwrap();
    eprintln!("corpus_sim: wrote {}", path.display());
}

fn compare_sim_with_expected(actual: &HashMap<String, String>, path: &Path) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
        panic!(
            "read {}: {} (run with HDLSIM_UPDATE_CORPUS_SIM_EXPECTED=1 to create)",
            path.display(),
            e
        )
    });
    let expected: HashMap<String, String> =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {}", path.display(), e));
    for (rel, status) in &expected {
        assert!(
            corpus_dir().join(rel).exists(),
            "expected_sim.json entry '{rel}' has no file on disk"
        );
        let actual_status = actual
            .get(rel)
            .unwrap_or_else(|| panic!("testbench file '{rel}' missing from this run"));
        assert!(
            rank(actual_status) >= rank(status),
            "{rel}: recorded status '{status}' but actual '{actual_status}' — regression?"
        );
    }
    for rel in actual.keys() {
        assert!(
            expected.contains_key(rel),
            "testbench file '{rel}' not in expected_sim.json — add it (or snapshot with HDLSIM_UPDATE_CORPUS_SIM_EXPECTED=1)"
        );
    }
    let pass = actual.values().filter(|s| *s == "pass").count();
    let fail = actual.values().filter(|s| *s == "fail").count();
    let timeout = actual.values().filter(|s| *s == "timeout").count();
    eprintln!(
        "corpus_sim: {}/{total} pass, {fail} fail, {timeout} timeout (expected_sim.json)",
        pass,
        total = actual.len()
    );
}

/// Compile a single self-contained testbench file (no `entity work.*` deps)
/// and simulate it. Used by the smoke test to avoid compiling the whole
/// 4.5k-file corpus group in debug mode.
fn compile_and_sim_single(path: &Path, entity: &str) -> (String, String) {
    let mut mgr = LibraryManager::new();
    mgr.add_library_dir("work", path.parent().unwrap());
    let mut design = hdl_ir::Design::default();
    mgr.compile_files(&mut design, &[path.to_path_buf()]);
    simulate_tb(&mut mgr, &mut design, entity)
}

/// Fast smoke test (not ignored): compile and simulate one self-contained
/// testbench to verify the harness works end-to-end without compiling the
/// whole corpus group.
#[test]
fn corpus_sim_smoke_one_testbench() {
    // ghdl7_gna_issue3323_tb.vhdl: self-contained (no entity work.* deps),
    // calls std.env.stop — exercises the full parse→lower→elab→sim pipeline.
    let path = corpus_dir().join("vhdl/ghdl7_gna_issue3323_tb.vhdl");
    assert!(
        path.exists(),
        "smoke testbench file missing: {}",
        path.display()
    );
    let (status, detail) = compile_and_sim_single(&path, "Tb_to_string");
    eprintln!(
        "corpus_sim smoke: {status} — {}",
        detail.lines().next().unwrap_or("")
    );
    assert_eq!(
        status, "pass",
        "smoke testbench should pass (std.env.stop, no assertions): {detail}"
    );
}
