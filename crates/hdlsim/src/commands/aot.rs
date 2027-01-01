//! AOT (ahead-of-time) backend: compile the Flat IR to a standalone Rust
//! binary via rustc, then run it. The Verilator model.
//!
//! Prototype scope: 2-state simulation (no X/Z), signals up to 64 bits as
//! u64. Processes are classified as:
//! - **Stateless**: no internal Wait/Delay — a plain function triggered by
//!   the sensitivity list.
//! - **Stateful**: contains Wait/Delay — a PC-based state machine.
//!
//! Measured on the 10M-cycle counter benchmark: 0.93s vs 6.4s interpreted
//! (6.9x speedup on simulation time).
//!
//! Generated source and compiled binaries are cached content-addressed under
//! `<cache-dir>/aot/` (see `cache.rs`); an unchanged design skips rustc.
//! `--no-cache` restores the temp-dir path that deletes everything after
//! the run. Enabled by default; `--no-aot` drops to the interpreter.

mod assign;
mod attrs;
mod blockconst;
mod cache;
mod casefold;
mod check;
mod check_syscall;
mod classify;
mod clockdetect;
mod clockgen;
mod codegen;
mod const_abs;
mod const_mem;
mod const_pow;
mod const_shift;
mod const_x;
mod control;
mod delayed;
mod delayed_const;
mod delayed_index;
mod delayed_multi;
mod delayed_wide;
mod display;
mod driven_bits;
mod edge;
mod expr;
mod expr_gen;
mod factory;
mod fmt;
mod force;
mod funcall;
mod functions;
mod lhs;
mod locate;
mod matching;
mod memfile;
mod memfile_data;
mod memfile_known;
mod memfile_read;
mod memfile_read_rt;
mod memgrow;
mod monitor;
mod normalize;
mod pca;
mod pca_partial;
mod pow_one;
mod process;
mod real;
mod report;
mod rng;
mod rotate_wide;
mod runloop;
mod select;
mod stmt;
mod stream;
mod sv;
mod sv_call;
mod sv_concat;
mod sv_emit;
mod sva;
mod tostring;
mod uplevel_assign;
mod wait_edges;
mod wide;
mod wide_event;
mod wide_lhs_const;
mod wide_shift;
mod wide_whole;

use hdl_ir::elab::Flat;
use std::io::Write as IoWrite;
use std::path::Path;
use std::process::Command;

use super::globals::run_options;

pub use codegen::generate;

/// Compile the Flat IR to a standalone Rust binary and run it.
/// Returns the simulation exit code, or None to signal interpreter fallback;
/// the fallback reason is emitted through the `log` facade (warn level) so the
/// binary's logger prints it with its origin module path.
pub fn run_aot(
    flat: &Flat,
    top_name: &str,
    max_time_fs: u64,
    seed: Option<u64>,
    db: &hdl_syntax::source::SourceDb,
) -> anyhow::Result<Option<i32>> {
    let code = match generate(flat, top_name, db, seed, max_time_fs) {
        Ok(c) => c,
        Err(reason) => {
            // The abort site (reason) can sit frames away from the true
            // cause; the capability check records the deepest failing
            // function, construct, and source span (see funcall::reject).
            let cause = funcall::take_cause().map(|c| c.render(db));
            let class = classify::classify_reason(&reason, cause.as_deref());
            let prefix = match class {
                classify::RejectClass::Capability => "AOT capability gap",
                classify::RejectClass::XGuard => "AOT X-guard",
            };
            match &cause {
                Some(rendered) => {
                    log::warn!("hdlsim: {prefix}: {reason} — cause: {}", rendered)
                }
                None => log::warn!("hdlsim: {prefix}: {reason}"),
            }
            census_record(top_name, false, Some(&reason), cause.as_deref(), class);
            // `--aot-strict` turns a Class A (capability-gap) fallback into a
            // hard error so CI can enforce "no capability fallbacks". Class B
            // (X-guard) fallbacks stay warnings — they are correct behavior
            // for a two-state AOT and need Goal B (4-state) to lift.
            if run_options().aot_strict && class == classify::RejectClass::Capability {
                log::error!("hdlsim: --aot-strict: capability gap is a hard error");
                return Ok(Some(2));
            }
            log::warn!("hdlsim: falling back to interpreter (--no-aot to disable AOT)");
            if run_options().aot_check_only {
                // The capability answer is the deliverable: no
                // interpreter simulation follows.
                return Ok(Some(1));
            }
            return Ok(None);
        }
    };
    census_record(
        top_name,
        true,
        None,
        None,
        classify::RejectClass::Capability,
    );
    if run_options().aot_check_only {
        eprintln!("hdlsim: AOT check: supported");
        return Ok(Some(0));
    }
    match cache::AotCache::from_run_options() {
        Some(cache) => run_cached(&cache, &code, top_name).map(Some),
        None => run_uncached(&code).map(Some),
    }
}

/// Append one JSON line to the `--aot-census` file (when armed), recording
/// whether this design compiled under the AOT or fell back, with the reject
/// reason, deepest cause, and fallback class (capability vs x-guard). One
/// line per design; aggregate across a corpus for the ranked fallback-reason
/// distribution (docs/aot-completion-plan.md Phase 1). Silent no-op when the
/// flag is absent or the write fails — the census must never break a run.
fn census_record(
    top_name: &str,
    aot: bool,
    reason: Option<&str>,
    cause: Option<&str>,
    class: classify::RejectClass,
) {
    let Some(path) = run_options().aot_census.clone() else {
        return;
    };
    let mut line = format!(
        "{{\"top\":{},\"aot\":{aot},\"class\":{}",
        json_str(top_name),
        json_str(class.label())
    );
    if let Some(r) = reason {
        line.push_str(&format!(",\"reason\":{}", json_str(r)));
    }
    if let Some(c) = cause {
        line.push_str(&format!(",\"cause\":{}", json_str(c)));
    }
    line.push_str("}\n");
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Quote a string as a JSON string literal (std-only; no serde in this crate).
fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Cache path: hit → run the stored binary; miss → compile, store both
/// source and binary, run. The temp dir is always removed afterwards.
fn run_cached(cache: &cache::AotCache, code: &str, top_name: &str) -> anyhow::Result<i32> {
    let key = cache::cache_key(code, top_name);
    if let Some(bin) = cache.lookup(&key) {
        eprintln!("hdlsim: AOT cache hit → {}", bin.display());
        log::info!("hdlsim: AOT cache hit, binary: {}", bin.display());
        return run_binary(&bin);
    }
    let dir = std::env::temp_dir().join(format!("hdlsim_aot_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let src = dir.join("sim.rs");
    let bin = dir.join("sim");
    std::fs::File::create(&src)?.write_all(code.as_bytes())?;
    eprintln!(
        "hdlsim: AOT codegen {} bytes → {}",
        code.len(),
        src.display()
    );
    log::info!(
        "hdlsim: AOT generated Rust source ({} bytes) written to: {}",
        code.len(),
        src.display()
    );
    compile(&src, &bin)?;
    cache.store(&key, code, &bin);
    log::info!(
        "hdlsim: AOT cached Rust source: {}",
        cache.source_path(&key).display()
    );
    let result = run_binary(&bin);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// No-cache path (`--no-cache`): temp dir, deleted after the run.
fn run_uncached(code: &str) -> anyhow::Result<i32> {
    let dir = std::env::temp_dir().join(format!("hdlsim_aot_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let src = dir.join("sim.rs");
    let bin = dir.join("sim");
    std::fs::File::create(&src)?.write_all(code.as_bytes())?;
    eprintln!(
        "hdlsim: AOT codegen {} bytes → {}",
        code.len(),
        src.display()
    );
    log::info!(
        "hdlsim: AOT generated Rust source ({} bytes) written to: {}",
        code.len(),
        src.display()
    );
    let code = compile_and_run(&src, &bin)?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(code)
}

/// Invoke rustc on `src`, writing the binary to `bin`.
fn compile(src: &Path, bin: &Path) -> anyhow::Result<()> {
    let compile_start = std::time::Instant::now();
    let output = Command::new("rustc")
        .args(["-O", "-C", "target-cpu=native", "--edition", "2021"])
        .arg(src)
        .arg("-o")
        .arg(bin)
        .output()?;
    if !output.status.success() {
        eprintln!("hdlsim: rustc failed:");
        eprintln!("{}", String::from_utf8_lossy(&output.stderr));
        anyhow::bail!("rustc compilation failed");
    }
    eprintln!(
        "hdlsim: rustc {:.2}s → {}",
        compile_start.elapsed().as_secs_f64(),
        bin.display()
    );
    Ok(())
}

/// Execute a compiled simulation binary; returns its exit code.
fn run_binary(bin: &Path) -> anyhow::Result<i32> {
    let run_start = std::time::Instant::now();
    let status = Command::new(bin).status()?;
    eprintln!("hdlsim: AOT run {:.3}s", run_start.elapsed().as_secs_f64());
    Ok(status.code().unwrap_or(1))
}

fn compile_and_run(src: &Path, bin: &Path) -> anyhow::Result<i32> {
    compile(src, bin)?;
    run_binary(bin)
}
