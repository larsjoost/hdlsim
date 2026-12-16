//! Real-world corpus simulation tests: standalone third-party VHDL testbenches
//! from `tests/corpus/` are elaborated and simulated (not just parsed/lowered
//! like `corpus.rs`), catching simulation-time bugs in real-world code.
//!
//! Discovery: scan `corpus/vhdl/` for files that declare a testbench entity
//! (name contains `tb` or `_tb` or is `tb`), use `std.env`/`assert severity`,
//! and do NOT reference vunit/osvvm/vpi/vhpi/vital frameworks. Each testbench
//! is compiled with only its transitive `entity work.*` dependencies (not the
//! whole 4.5k-file group) so one bad module cannot poison every elaboration.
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
        Some("vhd") | Some("vhdl") | Some("v") | Some("sv")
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
        if lower.strip_prefix("entity ").is_some() {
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

/// Extract instantiation target names from a VHDL source file: both
/// `entity work.X` / `entity lib.X` direct instantiations and component
/// declarations (`component X ... end component`). Returns unit names
/// lowercased.
fn entity_refs(text: &str) -> Vec<String> {
    let mut refs = Vec::new();
    let lower = text.to_lowercase();
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find("entity ") {
        rest = &rest[pos + 7..];
        let trimmed = rest.trim_start();
        let name: String = trimmed
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
            .collect();
        if !name.is_empty() {
            let unit = name.rsplit('.').next().unwrap_or(&name);
            refs.push(unit.to_string());
        }
        rest = trimmed;
    }
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find("component ") {
        rest = &rest[pos + 10..];
        let trimmed = rest.trim_start();
        let name: String = trimmed
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            refs.push(name);
        }
        rest = trimmed;
    }
    // Instantiation labels (`label : name` at line start, not `entity work.X`
    // which is already captured above): `a1: cmask generic map (...)`.
    for line in lower.lines() {
        let t = line.trim_start();
        if let Some(colon) = t.find(':') {
            let label = &t[..colon];
            if !label.is_empty()
                && label.chars().all(|c| c.is_alphanumeric() || c == '_')
                && !label.contains(' ')
            {
                let after = t[colon + 1..].trim_start();
                let name: String = after
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty()
                    && name != "entity"
                    && name != "component"
                    && name != "generic"
                    && name != "port"
                    && name != "is"
                    && !refs.contains(&name)
                {
                    refs.push(name);
                }
            }
        }
    }
    refs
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
/// not reference any verification framework. Returns one entry per (test-group
/// prefix, entity name) — multiple test groups can each have `entity tb`
/// because each is compiled as its own subset, but two files in the same
/// group declaring the same tb entity would collide at elaboration.
fn discover_testbenches() -> Vec<TbInfo> {
    let dir = corpus_dir().join("vhdl");
    let mut files: Vec<PathBuf> = all_vhdl_files(&dir);
    files.sort();

    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut out = Vec::new();
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        let lower = text.to_lowercase();
        if !lower.contains("std.env") && !lower.contains("severity") {
            continue;
        }
        if FRAMEWORK_MARKERS.iter().any(|m| lower.contains(m)) {
            continue;
        }
        let prefix = group_prefix(f);
        for entity in entity_names(&text) {
            let el = entity.to_lowercase();
            let is_tb = el == "tb" || el.starts_with("tb_") || el.ends_with("_tb");
            if !is_tb {
                continue;
            }
            if seen.insert((prefix.clone(), el)) {
                out.push(TbInfo {
                    file: f.clone(),
                    entity,
                });
            }
            break;
        }
    }
    out.sort_by(|a, b| a.file.cmp(&b.file));
    out
}

fn all_vhdl_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file() && is_source_file(p))
        .collect()
}

/// Extract `use work.X.all;` / `use work.X.Y;` package references (lowercased).
fn package_refs(text: &str) -> Vec<String> {
    let mut refs = Vec::new();
    let lower = text.to_lowercase();
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find("use ") {
        rest = &rest[pos + 4..];
        let trimmed = rest.trim_start();
        let name: String = trimmed
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
            .collect();
        if let Some(rest) = name.strip_prefix("work.") {
            let pkg = rest.rsplit('.').next().unwrap_or("");
            let pkg = pkg.trim_end_matches(".all");
            if !pkg.is_empty() {
                refs.push(pkg.to_string());
            }
        }
        rest = trimmed;
    }
    refs
}

/// Build an index: lowercase unit name → all files declaring it, for all
/// VHDL files in `corpus/vhdl/` (entities AND packages). Resolution prefers
/// a file whose name shares the test-group prefix with the referrer (e.g.
/// `ghdl6_synth_comp02_*` for `ghdls_synth_comp02_tb_mixer.vhdl`), falling
/// back to the alphabetically first file.
fn entity_index() -> HashMap<String, Vec<PathBuf>> {
    let mut index: HashMap<String, Vec<PathBuf>> = HashMap::new();
    // Main corpus first (higher priority in resolution), then DUT stubs.
    for dir in ["vhdl", "vhdl-dut"] {
        let mut files = all_vhdl_files(&corpus_dir().join(dir));
        files.sort();
        for f in &files {
            let Ok(text) = std::fs::read_to_string(f) else {
                continue;
            };
            for entity in entity_names(&text) {
                index
                    .entry(entity.to_lowercase())
                    .or_default()
                    .push(f.clone());
            }
            for pkg in package_names(&text) {
                index.entry(pkg.to_lowercase()).or_default().push(f.clone());
            }
            for module in verilog_module_names(&text) {
                index
                    .entry(module.to_lowercase())
                    .or_default()
                    .push(f.clone());
            }
        }
    }
    index
}

/// Extract Verilog module names (`module X (...);`) from a source file.
fn verilog_module_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let lower = text.to_lowercase();
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find("module ") {
        rest = &rest[pos + 7..];
        let trimmed = rest.trim_start();
        let name: String = trimmed
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            names.push(name);
        }
        rest = trimmed;
    }
    names
}

/// The test-group prefix of a corpus file: the file stem up to the first
/// `_tb_` / `_tb` suffix, or the full stem. Used to prefer same-group files
/// when resolving `entity work.X` / `use work.X.all` references.
fn group_prefix(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    for sep in ["_tb_", "_tb"] {
        if let Some(pos) = stem.find(sep) {
            return stem[..pos].to_string();
        }
    }
    stem
}

/// Pick the best file for `ref_name` from `candidates`, preferring one whose
/// group prefix matches `referrer`'s.
fn pick_dep_file(
    ref_name: &str,
    referrer: &Path,
    index: &HashMap<String, Vec<PathBuf>>,
) -> Option<PathBuf> {
    let candidates = index.get(ref_name)?;
    if candidates.len() == 1 {
        return Some(candidates[0].clone());
    }
    let prefix = group_prefix(referrer);
    candidates
        .iter()
        .find(|f| group_prefix(f) == prefix)
        .or_else(|| candidates.first())
        .cloned()
}

/// Extract package names declared in a VHDL source file.
fn package_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        let lower = trimmed.to_lowercase();
        if lower.strip_prefix("package ").is_some() {
            let orig_rest = &trimmed["package ".len()..];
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

/// Resolve the transitive closure of files needed to compile `tb_file`:
/// the testbench file plus every file that declares an entity/component
/// referenced via `entity work.X` or a component, and every package
/// referenced via `use work.X.all` (transitively). Returns sorted file list.
fn resolve_tb_files(tb_file: &Path, index: &HashMap<String, Vec<PathBuf>>) -> Vec<PathBuf> {
    let mut needed: HashSet<PathBuf> = HashSet::new();
    let mut queue: Vec<PathBuf> = vec![tb_file.to_path_buf()];
    while let Some(f) = queue.pop() {
        if !needed.insert(f.clone()) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        for ref_name in entity_refs(&text).into_iter().chain(package_refs(&text)) {
            if let Some(dep_file) = pick_dep_file(&ref_name, &f, index) {
                if !needed.contains(&dep_file) {
                    queue.push(dep_file);
                }
            }
        }
    }
    let mut files: Vec<PathBuf> = needed.into_iter().collect();
    files.sort();
    files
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

/// Default max simulation time in femtoseconds (10 us).
const MAX_TIME_FS: u64 = 10_000_000_000;

/// Compile a subset of `corpus/vhdl/` files as a `work` library and simulate
/// `entity` as the top. Returns ("pass" | "fail" | "timeout", detail_message).
fn compile_and_simulate(files: &[PathBuf], entity: &str) -> (String, String) {
    let dir = corpus_dir().join("vhdl");
    let mut mgr = LibraryManager::new();
    mgr.add_library_dir("neorv32", &dir);
    mgr.add_library_dir("unisim", &dir);
    mgr.add_library_dir("work", &dir);
    mgr.add_library_dir("work", &corpus_dir().join("vhdl-dut"));
    mgr.add_library_dir("ieee_dummy", &corpus_dir().join("vhdl-ieee-dummy"));
    let mut design = hdl_ir::Design::default();
    mgr.compile_files(&mut design, files);

    let top = design
        .modules
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case(entity))
        .map(|m| m.name.clone())
        .unwrap_or_else(|| entity.to_string());
    // If the entity has multiple architectures (modules named `entity/arch`),
    // try each one — the default (last) may be a negative test variant.
    let arch_tops: Vec<String> = design
        .modules
        .iter()
        .filter(|m| {
            m.name.len() > top.len()
                && m.name[..top.len()].eq_ignore_ascii_case(&top)
                && m.name.as_bytes()[top.len()] == b'/'
        })
        .map(|m| m.name.clone())
        .collect();
    // Only try explicit architectures when there are multiple (2–5) — with a
    // single arch the default already picks it, and with dozens we'd blow the
    // wall-clock budget trying each.
    let candidates: Vec<String> = if (2..=5).contains(&arch_tops.len()) {
        let mut c = vec![top.clone()];
        c.extend(arch_tops);
        c
    } else {
        vec![top.clone()]
    };
    let mut best = ("fail".to_string(), "no architecture elaborated".to_string());
    for cand in &candidates {
        let flat = match elab::elaborate_with(&mut design, cand, &mut mgr) {
            Ok(f) => f,
            Err(e) => {
                best = ("fail".to_string(), format!("elab error: {e}"));
                continue;
            }
        };
        let (status, detail) = run_sim(flat);
        if rank(&status) > rank(&best.0) {
            best = (status, detail);
        }
        if best.0 == "pass" {
            break;
        }
    }
    best
}

/// Run a simulator to completion and classify the result.
fn run_sim(flat: hdl_ir::elab::Flat) -> (String, String) {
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
    // std.env.stop/finish sets a stop cause even when no SimEvent was emitted.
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

/// Wall-clock timeout per testbench: some corpus files hang in compile/elab
/// (e.g. a 280×300 array initializer) or loop in delta cycles.
const WALLCLOCK_TIMEOUT_SECS: u64 = 60;

/// Run `f` on a big-stack thread with a wall-clock timeout. On timeout the
/// thread is detached (cannot be killed) and the testbench is marked
/// "timeout" so the run can continue.
fn run_with_big_stack_timeout(
    f: impl FnOnce() -> (String, String) + Send + 'static,
    secs: u64,
) -> (String, String) {
    use std::sync::mpsc;
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::Builder::new()
        .stack_size(512 * 1024 * 1024)
        .spawn(move || {
            let r = f();
            let _ = tx.send(r);
        })
        .unwrap();
    match rx.recv_timeout(std::time::Duration::from_secs(secs)) {
        Ok(r) => r,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            drop(handle);
            (
                "timeout".to_string(),
                format!("wall-clock timeout after {}s", secs),
            )
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            ("fail".to_string(), "worker thread panicked".to_string())
        }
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

        let index = entity_index();
        eprintln!("corpus_sim: entity index has {} entries", index.len());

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
            let files = resolve_tb_files(&tb.file, &index);
            let entity = tb.entity.clone();
            let (status, detail) = run_with_big_stack_timeout(
                move || compile_and_simulate(&files, &entity),
                WALLCLOCK_TIMEOUT_SECS,
            );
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
    compile_and_simulate(&[path.to_path_buf()], entity)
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
