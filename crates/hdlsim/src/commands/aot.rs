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

mod assign;
mod attrs;
mod casefold;
mod check;
mod clockdetect;
mod clockgen;
mod codegen;
mod const_abs;
mod const_mem;
mod const_pow;
mod control;
mod delayed;
mod display;
mod edge;
mod expr;
mod factory;
mod fmt;
mod force;
mod funcall;
mod functions;
mod lhs;
mod matching;
mod memfile;
mod memfile_data;
mod memfile_known;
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
mod wide;

use hdl_ir::elab::Flat;
use std::io::Write as IoWrite;
use std::process::Command;

pub use codegen::generate;

/// Compile the Flat IR to a standalone Rust binary and run it.
/// Returns the simulation exit code, or None to signal interpreter fallback.
pub fn run_aot(flat: &Flat, top_name: &str, _max_time_fs: u64) -> anyhow::Result<Option<i32>> {
    let code = match generate(flat, top_name) {
        Ok(c) => c,
        Err(reason) => {
            eprintln!("hdlsim: AOT not supported: {reason}");
            eprintln!("hdlsim: falling back to interpreter (drop --aot)");
            return Ok(None);
        }
    };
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
    let code = compile_and_run(&src, &bin)?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(Some(code))
}

fn compile_and_run(src: &std::path::Path, bin: &std::path::Path) -> anyhow::Result<i32> {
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
    let run_start = std::time::Instant::now();
    let status = Command::new(bin).status()?;
    eprintln!("hdlsim: AOT run {:.3}s", run_start.elapsed().as_secs_f64());
    Ok(status.code().unwrap_or(1))
}
