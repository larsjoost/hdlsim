//! `hdlsim deps` — list every source file a top-level unit depends on,
//! transitively. Compiles the given files, elaborates the top (which resolves
//! missing units on demand from the libraries), then prints the compiled
//! file set. `--format json` instead prints every file mapped to its direct
//! dependencies, so a hierarchical dependency tree can be generated.
//!
//! A design unit no library provides does not fail the run: the closure is
//! completed as far as resolution reaches, each missing unit is reported as
//! a `warning[W0601]` (and as a `missing` list under `--format json`), and
//! the exit code stays 0 — the file list is the design's sources, minus the
//! units that do not exist.

use super::{build_manager, parse_with, remap_into_bundle, Command, CommonArgs};
use clap::{Parser, ValueEnum};
use hdl_ir::elab;
use hdl_ir::Design;
use hdl_syntax::diagnostic::Diagnostic;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Output format of `hdlsim deps`.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum DepsFormat {
    /// One canonical path per line, sorted.
    Text,
    /// JSON object with the top and every file mapped to its direct
    /// dependencies — tree-ready.
    Json,
}

#[derive(Parser)]
#[command(
    about = "list the files a design needs, in compile order: hdlsim deps [--top tb] [files] [--format json]"
)]
struct DepsArgs {
    #[command(flatten)]
    common: CommonArgs,
    /// Top-level unit to elaborate (default: the single compiled module).
    #[arg(long)]
    top: Option<String>,
    /// Output format: text (one file per line) or json (per-file direct deps).
    #[arg(long, value_enum, default_value_t = DepsFormat::Text)]
    format: DepsFormat,
    /// Source files.
    files: Vec<PathBuf>,
}

pub struct Deps;

impl Command for Deps {
    fn name(&self) -> &'static str {
        "deps"
    }
    fn about(&self) -> &'static str {
        "list the files a design needs, in compile order: hdlsim deps [--top tb] [files] [--format json]"
    }
    fn run(&self, args: &[String]) -> anyhow::Result<i32> {
        let a = match parse_with::<DepsArgs>("deps", args) {
            Ok(a) => a,
            Err(code) => return Ok(code),
        };
        let opts = a.common.into_opts()?;
        // Files may be omitted when --top is given: the top (and its
        // dependencies) are then resolved on demand from the libraries.
        if a.files.is_empty() && a.top.is_none() {
            return Err(anyhow::anyhow!(
                "no input files (or pass --top to resolve from libraries)"
            ));
        }
        let (mut mgr, root) = build_manager(&opts)?;
        let files: Vec<PathBuf> = a
            .files
            .iter()
            .map(|f| remap_into_bundle(f, &root))
            .collect();
        let mut design = Design::default();
        mgr.compile_files(&mut design, &files);
        let top = match &a.top {
            Some(t) => t.clone(),
            None => super::pick_default_top(&design)?,
        };
        // Elaborating the top pulls in every transitively referenced unit.
        let (missing, mut failed) = elaborate_closure(&mut design, &top, &mut mgr);
        if mgr.diags().has_errors() {
            super::emit_diags(mgr.diags(), mgr.db());
            failed = true;
        }
        if failed {
            return Ok(1);
        }
        match a.format {
            DepsFormat::Text => {
                for f in mgr.compiled_files() {
                    println!("{}", f.display());
                }
            }
            DepsFormat::Json => print_json(&top, &mgr, &design, &missing)?,
        }
        Ok(0)
    }
}

/// Elaborate `top` and collect the design's missing units. Elaboration pulls
/// the closure on demand; when it fails, [`elab::unresolved_instance_targets`]
/// completes the closure as far as resolution reaches. Units that remain
/// unresolvable are reported as `warning[W0601]` diagnostics (emitted here)
/// and returned — that class of failure does NOT fail the run. Any other
/// elaboration failure (and an error scan that finds nothing missing) does:
/// the bool is true then.
fn elaborate_closure(
    design: &mut Design,
    top: &str,
    mgr: &mut hdl_lib::LibraryManager,
) -> (Vec<elab::MissingUnit>, bool) {
    let res = elab::elaborate_with(design, top, mgr);
    let mut missing: Vec<elab::MissingUnit> = Vec::new();
    if let Err(e) = res {
        eprintln!("hdlsim deps: elaboration error: {}", e);
        missing = elab::unresolved_instance_targets(design, mgr);
        if missing.is_empty() {
            return (missing, true);
        }
        for u in &missing {
            let detail = u.detail.clone().unwrap_or_else(|| {
                "no library provided this unit; add -L name=path or generate the missing IP \
                 output products"
                    .to_string()
            });
            mgr.diags_mut().push(
                Diagnostic::warning(
                    "W0601",
                    None,
                    format!(
                        "design unit '{}' not found (referenced by {})",
                        u.name, u.referenced_by
                    ),
                )
                .with_help(detail),
            );
        }
        super::emit_diags(mgr.diags(), mgr.db());
    }
    (missing, false)
}

/// `--format json`: `{"top": ..., "files": {path: [direct deps...]}, "missing":
/// [{"unit": ..., "referenced_by": ...}]}` — every compiled file appears (empty
/// list when it has no outgoing edges), so the consumer can walk the hierarchy
/// from the top's file. `missing` lists the design units no library provides
/// (empty when all resolved). BTreeMap keys keep the output deterministic.
fn print_json(
    top: &str,
    mgr: &hdl_lib::LibraryManager,
    design: &Design,
    missing: &[elab::MissingUnit],
) -> anyhow::Result<()> {
    let files: BTreeMap<String, Vec<String>> = mgr
        .file_deps(design)
        .into_iter()
        .map(|(f, deps)| {
            (
                f.display().to_string(),
                deps.iter().map(|d| d.display().to_string()).collect(),
            )
        })
        .collect();
    let missing: Vec<serde_json::Value> = missing
        .iter()
        .map(|u| {
            serde_json::json!({
                "unit": u.name,
                "referenced_by": u.referenced_by,
            })
        })
        .collect();
    let out = serde_json::json!({ "top": top, "files": files, "missing": missing });
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}
