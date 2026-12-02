//! `hdlsim deps` — list every source file a top-level unit depends on,
//! transitively. Compiles the given files, elaborates the top (which resolves
//! missing units on demand from the libraries), then prints the compiled
//! file set. `--format json` instead prints every file mapped to its direct
//! dependencies, so a hierarchical dependency tree can be generated.

use super::{build_manager, parse_with, remap_into_bundle, Command, CommonArgs};
use clap::{Parser, ValueEnum};
use hdl_ir::elab;
use hdl_ir::Design;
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
        let res = elab::elaborate_with(&mut design, &top, &mut mgr);
        let mut failed = false;
        if let Err(e) = res {
            eprintln!("hdlsim deps: elaboration error: {}", e);
            failed = true;
        }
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
            DepsFormat::Json => print_json(&top, &mgr, &design)?,
        }
        Ok(0)
    }
}

/// `--format json`: `{"top": ..., "files": {path: [direct deps...]}}` — every
/// compiled file appears (empty list when it has no outgoing edges), so the
/// consumer can walk the hierarchy from the top's file. BTreeMap keys keep
/// the output deterministic.
fn print_json(top: &str, mgr: &hdl_lib::LibraryManager, design: &Design) -> anyhow::Result<()> {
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
    let out = serde_json::json!({ "top": top, "files": files });
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}
