//! Compile/elaborate/build helpers for `hdlsim run` (see `run.rs`).

use super::run::RunArgs;
use super::{build_manager, emit_diags, remap_into_bundle, CommonOpts};
use hdl_ir::elab;
use hdl_ir::Design;
use hdl_lib::LibraryManager;
use hdl_sim::Simulator;
use std::path::PathBuf;

/// Compile the explicit files, then elaborate the top: a `--top` value or the
/// default top pick. `None` = compile/elaborate errors or a phase memory
/// limit — the diagnostics are already printed, exit 1.
pub(super) fn compile_and_elaborate(
    opts: &CommonOpts,
    a: &RunArgs,
) -> anyhow::Result<Option<(LibraryManager, Design, elab::Flat)>> {
    let (mut mgr, root) = build_manager(opts)?;
    let files: Vec<PathBuf> = a
        .files
        .iter()
        .map(|f| remap_into_bundle(f, &root))
        .collect();
    let mut design = Design::default();
    let compile_phase = crate::phase::Phase::start("compile");
    mgr.compile_files(&mut design, &files);
    compile_phase.done(format!("{} modules", design.modules.len()));
    if mgr.diags().has_errors() {
        emit_diags(mgr.diags(), mgr.db());
        return Ok(None);
    }
    if crate::phase::over_mem_limit("compile") {
        return Ok(None);
    }
    let top_name = match &a.top {
        Some(t) => t.clone(),
        None => super::pick_default_top(&design)?,
    };
    let generics = super::parse_generics(&a.generic)?;
    let flat = elaborate_top(&mut design, &top_name, &mut mgr, &generics)?;
    if crate::phase::over_mem_limit("elaborate") {
        return Ok(None);
    }
    if !mgr.diags().is_empty() {
        emit_diags(mgr.diags(), mgr.db());
    }
    if mgr.diags().has_errors() {
        // On-demand resolution compiles dependencies during elaboration;
        // their errors must stop the run here — simulating a design that
        // failed to compile produces garbage results (or hangs).
        return Ok(None);
    }
    // `--optimise`/`--optimise-verbose`: prune the elaborated design before
    // it reaches sim-init (and the parallel dispatcher).
    let mut flat = flat;
    if a.optimise || a.optimise_verbose {
        apply_optimise(&mut flat, a);
    }
    Ok(Some((mgr, design, flat)))
}

/// Re-lower the top with `-g NAME=VALUE` overrides applied and report the
/// elaborate phase line.
pub(super) fn elaborate_top(
    design: &mut Design,
    top_name: &str,
    mgr: &mut LibraryManager,
    generics: &[(String, String)],
) -> anyhow::Result<elab::Flat> {
    let elab_phase = crate::phase::Phase::start("elaborate");
    mgr.set_stage(&format!("elaborating design {top_name}"));
    let flat = elab::elaborate_with_opts(design, top_name, mgr, true, generics)
        .map_err(|e| anyhow::anyhow!("elaboration error: {}", e))?;
    elab_phase.done(format!(
        "{} signals, {} processes, {} assigns, max-mem-depth {}",
        flat.signals.len(),
        flat.procs.len(),
        flat.assigns.len(),
        flat.signals.iter().filter_map(|s| s.mem).max().unwrap_or(0)
    ));
    mgr.set_stage("");
    Ok(flat)
}

/// `--optimise`/`--optimise-verbose`: prune the elaborated design of unread
/// signals and of the processes/assigns that only drive them, keeping
/// everything the probes watch. Prints the summary line — and with
/// `--optimise-verbose` every removed item — to stderr.
pub(super) fn apply_optimise(flat: &mut elab::Flat, a: &RunArgs) {
    let report = hdl_ir::optimise::optimise(flat, &probe_patterns(a));
    if a.optimise_verbose {
        for name in &report.removed_signals {
            eprintln!("hdlsim: optimise: removed signal {name}");
        }
        for name in &report.removed_procs {
            eprintln!("hdlsim: optimise: removed process {name}");
        }
        for name in &report.removed_assigns {
            eprintln!("hdlsim: optimise: removed assign {name}");
        }
    }
    eprintln!(
        "hdlsim: optimise: removed {} signal(s), {} process(es), {} assign(s) — kept {} signal(s), {} process(es)",
        report.removed_signals.len(),
        report.removed_procs.len(),
        report.removed_assigns.len(),
        report.kept_signals,
        report.kept_procs
    );
}

/// The probe name patterns that must survive `--optimise`: `--watch`
/// (comma-separated names), `--when` (`name[=value][@T0-T1]`), `--examine`
/// (`name[@T]`), and `--trace-assign` (names).
fn probe_patterns(a: &RunArgs) -> Vec<String> {
    let mut pats: Vec<String> = Vec::new();
    if let Some(w) = &a.watch {
        for s in w.split(',') {
            push_pattern(&mut pats, s);
        }
    }
    for spec in &a.when {
        // The name is the part before the first '=' or '@'.
        let name = spec.split(['@', '=']).next().unwrap_or(spec);
        push_pattern(&mut pats, name);
    }
    for spec in &a.examine {
        let name = match spec.rsplit_once('@') {
            Some((n, _)) => n,
            None => spec.as_str(),
        };
        push_pattern(&mut pats, name);
    }
    for spec in &a.trace_assign {
        push_pattern(&mut pats, spec);
    }
    pats
}

/// Trim one probe name and keep it when non-empty.
fn push_pattern(pats: &mut Vec<String>, name: &str) {
    let n = name.trim();
    if !n.is_empty() {
        pats.push(n.to_string());
    }
}

/// Restore from `--restore`, or build fresh after the allocation guard.
/// `None` = the `sim-init` phase crossed the memory limit.
pub(super) fn build_sim(
    flat: elab::Flat,
    restore: Option<&PathBuf>,
) -> anyhow::Result<Option<Simulator>> {
    let init_phase = crate::phase::Phase::start("sim-init");
    let sim = match restore {
        Some(p) => Simulator::restore_checkpoint(flat, p).map_err(anyhow::Error::msg)?,
        None => {
            // Refuse runaway allocations with the top-allocator report
            // instead of aborting inside the first big `vec![…]`.
            Simulator::alloc_report(&flat).map_err(anyhow::Error::msg)?;
            Simulator::new(flat)
        }
    };
    init_phase.done("state initialized");
    if crate::phase::over_mem_limit("sim-init") {
        return Ok(None);
    }
    Ok(Some(sim))
}
