//! `hdlsim check` — compile only (parse + lower + resolve), print diagnostics,
//! no simulation. Like `vlog -lint` / `ghdl -a`.

use super::{
    build_manager, emit_diags, error_format, parse_with, remap_into_bundle, Command, CommonArgs,
    ErrorFormat,
};
use anyhow::Context as _;
use clap::Parser;
use hdl_ir::elab;
use hdl_ir::Design;
use hdl_lib::LibraryManager;
use hdl_syntax::diagnostic::Severity;
use hdl_syntax::source::SourceDb;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    about = "compile and report errors/warnings without simulating; --syntax-only parses just the named files: hdlsim check [files]"
)]
struct CheckArgs {
    #[command(flatten)]
    common: CommonArgs,
    /// Parse only: report lexical/syntax errors for each file on its own,
    /// without compiling dependencies or resolving libraries. Fast check
    /// for a file you just edited.
    #[arg(long)]
    syntax_only: bool,
    /// Source files to compile.
    files: Vec<PathBuf>,
}

pub struct Check;

/// Parse each file standalone and report lexical/syntax diagnostics. No
/// libraries, no dependency compilation: a file that references units it
/// does not define still passes if its syntax is valid.
fn syntax_only(label: &str, files: &[PathBuf]) -> anyhow::Result<i32> {
    let mut db = SourceDb::new();
    let mut all_diags = hdl_syntax::diagnostic::Diagnostics::new();
    for f in files {
        let text =
            std::fs::read_to_string(f).with_context(|| format!("cannot read {}", f.display()))?;
        let id = db
            .add_file(f.display().to_string(), text)
            .map_err(anyhow::Error::msg)?;
        let ext = f
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some("v") | Some("sv") => parse_verilog_syntax_only(&mut db, id, f, &mut all_diags),
            _ => {
                all_diags.extend(hdl_syntax::vhdl::parser::parse_file(id, db.file(id)).diags);
            }
        }
    }
    if error_format() == ErrorFormat::Json {
        eprint!("{}", all_diags.render_all_json(&db));
    } else {
        for d in &all_diags.items {
            eprint!("{}", d.render(&db));
        }
    }
    let errors = all_diags
        .items
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    if all_diags.has_errors() {
        println!("{label}: {errors} error(s)");
        Ok(1)
    } else if all_diags.is_empty() {
        println!("{label}: ok ({} file(s))", files.len());
        Ok(0)
    } else {
        println!("{label}: ok ({} warning(s))", all_diags.items.len());
        Ok(0)
    }
}

/// Preprocess + parse one Verilog file. The compile pipeline preprocesses
/// Verilog before parsing; syntax-only must see the same text or every
/// macro-using file would fail here while compiling fine.
fn parse_verilog_syntax_only(
    db: &mut SourceDb,
    id: hdl_syntax::source::FileId,
    f: &std::path::Path,
    all_diags: &mut hdl_syntax::diagnostic::Diagnostics,
) {
    let mut macros = HashMap::new();
    let mut pdiags = Vec::new();
    let expanded =
        hdl_syntax::verilog::preproc::preprocess(id, db.file(id), &[], &mut macros, &mut pdiags);
    all_diags.extend(pdiags);
    let id2 = db
        .add_file(f.display().to_string(), expanded)
        .map_err(anyhow::Error::msg);
    if let Ok(id2) = id2 {
        all_diags.extend(hdl_syntax::verilog::parser::parse_file(id2, db.file(id2)).diags);
    }
}

impl Command for Check {
    fn name(&self) -> &'static str {
        "check"
    }
    fn about(&self) -> &'static str {
        "compile and report errors/warnings without simulating; --syntax-only parses just the named files: hdlsim check [files]"
    }
    fn run(&self, args: &[String]) -> anyhow::Result<i32> {
        let a = match parse_with::<CheckArgs>("check", args) {
            Ok(a) => a,
            Err(code) => return Ok(code),
        };
        let opts = a.common.into_opts()?;
        if a.files.is_empty() {
            return Err(anyhow::anyhow!("no input files"));
        }
        if a.syntax_only {
            return syntax_only("hdlsim check --syntax-only", &a.files);
        }
        let (mut mgr, root) = build_manager(&opts)?;
        let files: Vec<PathBuf> = a
            .files
            .iter()
            .map(|f| remap_into_bundle(f, &root))
            .collect();
        let mut design = Design::default();
        compile_and_check(&mut mgr, &mut design, &files)
    }
}

/// Compile the files and elaborate every compiled top-level candidate (each
/// module that nothing instantiates) so missing dependencies are reported
/// too, then print the summary. The elaborate phase names the five slowest
/// tops — the first place to look when check feels slow.
fn compile_and_check(
    mgr: &mut LibraryManager,
    design: &mut Design,
    files: &[PathBuf],
) -> anyhow::Result<i32> {
    let compile_phase = crate::phase::Phase::start("compile");
    mgr.compile_files(design, files);
    compile_phase.done(format!("{} modules", design.modules.len()));
    let tops: Vec<String> = design.modules.iter().map(|m| m.name.clone()).collect();
    let elab_phase = crate::phase::Phase::start("elaborate");
    let mut slowest: Vec<(std::time::Duration, String)> = Vec::new();
    for t in &tops {
        // No simulation follows, so package function bodies need not be
        // copied into each elaboration (O(all bodies) per top otherwise).
        let t0 = std::time::Instant::now();
        mgr.set_stage(&format!("elaborating design {t}"));
        let _ = elab::elaborate_with_opts(design, t, mgr, false, &[]);
        slowest.push((t0.elapsed(), t.clone()));
    }
    mgr.set_stage("");
    slowest.sort_unstable_by_key(|e| std::cmp::Reverse(e.0));
    slowest.truncate(5);
    elab_phase.done(format!(
        "{} tops; slowest: {}",
        tops.len(),
        slowest
            .iter()
            .map(|(d, t)| format!("{t} {:.1}s", d.as_secs_f32()))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let diags = mgr.diags();
    if !diags.is_empty() {
        emit_diags(diags, mgr.db());
    }
    if diags.has_errors() {
        println!("hdlsim check: {} error(s)", diags.items.len());
        Ok(1)
    } else {
        println!(
            "hdlsim check: ok ({} modules, {} diagnostics)",
            design.modules.len(),
            diags.items.len()
        );
        Ok(0)
    }
}

/// `hdlsim syntax` — short form of `check --syntax-only`: parse the named
/// files, report lexical/syntax diagnostics, nothing else. The fast check
/// for an edit→check loop (no libraries, no compilation, no elaboration).
pub struct SyntaxCmd;

#[derive(Parser)]
#[command(
    about = "parse-only check of the named files (short for check --syntax-only): hdlsim syntax file.vhd"
)]
struct SyntaxArgs {
    /// Source files to parse.
    files: Vec<PathBuf>,
}

impl Command for SyntaxCmd {
    fn name(&self) -> &'static str {
        "syntax"
    }
    fn about(&self) -> &'static str {
        "parse-only check of the named files (short for check --syntax-only): hdlsim syntax file.vhd"
    }
    fn run(&self, args: &[String]) -> anyhow::Result<i32> {
        let a = match parse_with::<SyntaxArgs>("syntax", args) {
            Ok(a) => a,
            Err(code) => return Ok(code),
        };
        if a.files.is_empty() {
            return Err(anyhow::anyhow!("no input files"));
        }
        syntax_only("hdlsim syntax", &a.files)
    }
}
