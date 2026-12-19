//! # hdl-sim
//!
//! Event-driven simulation kernel: multi-state values, time, delta-cycle
//! scheduler, observer bus. Embeddable as a library — other applications can run
//! a simulation and react to [`SimEvent`]s with their own [`Observer`]s.
//!
//! Pipeline position: consumes [`hdl_ir::elab::Flat`], emits events to observers
//! (wave sinks, coverage, live server).
//!
//! # Layout
//! - [`events`]: the closed `SimEvent` enum + `Observer` trait (extension seam).
//! - [`sim`]: the `Simulator` (active/NBA/time regions, process frames).
//! - [`rand`]: seeded RNG + constraint solver behind `$urandom`/`$rand_solve`.
//! - [`debug`]: debugging helpers — value/time formatting, a signal [`debug::Watcher`],
//!   and design introspection on the simulator.
//!
//! # Invariants
//! - Deterministic for a fixed design and RNG seed.
//! - Observers get immutable event snapshots; they cannot corrupt the kernel.
//! - The kernel never panics on design content; runtime problems are events.

pub mod bmc;
pub mod coverage;
pub mod debug;
pub mod events;
pub mod meminfo;
pub mod rand;
pub mod sat;
pub mod sim;

pub use events::{MessageSeverity, NullObserver, Observer, SimEvent};
pub use sim::{set_progress_interval, Simulator, StopReason};

/// Transcript output format for the global `--transcript-format human|json`
/// flag. `Json` renders one JSON object per transcript event (JSON Lines) so
/// agents and scripts can consume run output without scraping prose.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TranscriptFormat {
    Human,
    Json,
}

static TRANSCRIPT_FORMAT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Arm the transcript output format (called from the CLI's global args).
pub fn set_transcript_format(f: TranscriptFormat) {
    TRANSCRIPT_FORMAT.store(
        match f {
            TranscriptFormat::Human => 0,
            TranscriptFormat::Json => 1,
        },
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// The armed transcript output format (`Human` until the CLI says otherwise).
pub fn transcript_format() -> TranscriptFormat {
    match TRANSCRIPT_FORMAT.load(std::sync::atomic::Ordering::Relaxed) {
        1 => TranscriptFormat::Json,
        _ => TranscriptFormat::Human,
    }
}

/// True when the transcript format is JSON Lines.
pub fn transcript_json() -> bool {
    transcript_format() == TranscriptFormat::Json
}

/// Escape a string for embedding in a JSON string value.
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}
