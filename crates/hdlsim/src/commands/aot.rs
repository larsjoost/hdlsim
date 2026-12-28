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
mod cache;
mod casefold;
mod check;
mod clockdetect;
mod clockgen;
mod codegen;
mod const_abs;
mod const_mem;
mod const_pow;
mod const_shift;
mod control;
mod delayed;
mod display;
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
mod monitor;
mod normalize;
mod pca;
mod process;
mod real;
mod runloop;
mod select;
mod stmt;
mod stream;
mod sva;
mod tostring;
mod wait_edges;
mod wide;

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
    _max_time_fs: u64,
    db: &hdl_syntax::source::SourceDb,
) -> anyhow::Result<Option<i32>> {
    let code = match generate(flat, top_name, db) {
        Ok(c) => c,
        Err(reason) => {
            // The abort site (reason) can sit frames away from the true
            // cause; the capability check records the deepest failing
            // function, construct, and source span (see funcall::reject).
            match funcall::take_cause() {
                Some(cause) => {
                    log::warn!(
                        "hdlsim: AOT not supported: {reason} — cause: {}",
                        cause.render(db)
                    )
                }
                None => log::warn!("hdlsim: AOT not supported: {reason}"),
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
    if run_options().aot_check_only {
        eprintln!("hdlsim: AOT check: supported");
        return Ok(Some(0));
    }
    match cache::AotCache::from_run_options() {
        Some(cache) => run_cached(&cache, &code, top_name).map(Some),
        None => run_uncached(&code).map(Some),
    }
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
