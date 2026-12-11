//! Compile watchdog: "what is the pipeline doing right now" reporting.
//!
//! A single compile stage can legitimately run for minutes (one package body
//! lowering thousands of constants) with no code point to check a clock — the
//! watchdog thread observes a shared stage cell from the outside and prints
//! "still <stage> for Ns" when one stage outlives the interval. Same knob as
//! the simulator's heartbeat (`hdl-sim`): one setting means "report
//! long-running operations".

/// Heartbeat interval for the compile watchdog (`--progress-sec <s>`):
/// when > 0, `compile_files` spawns a watchdog that reports a compile
/// stage (parsing, dependency resolution, lowering) that outlives the
/// interval. Same knob as the simulator's heartbeat (`hdl-sim`):
/// one setting means "report long-running operations". Armed explicitly
/// by the CLI — environment variables have no spell check.
static PROGRESS_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Arm the compile watchdog heartbeat. Library users call this instead of
/// setting an environment variable; the CLI maps `--progress-sec` here.
pub fn set_progress_interval(d: std::time::Duration) {
    PROGRESS_MS.store(
        u64::try_from(d.as_millis()).unwrap_or(u64::MAX),
        std::sync::atomic::Ordering::Relaxed,
    );
}

fn progress_interval() -> std::time::Duration {
    std::time::Duration::from_millis(PROGRESS_MS.load(std::sync::atomic::Ordering::Relaxed))
}

/// Watchdog cadence when `--progress` arms it without an explicit
/// `--progress-sec`: tight enough that the 100–200 s lowering stretches the
/// design trees produce still print a few lines, loose enough that fast
/// compiles stay silent.
pub(crate) const DEFAULT_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

/// The watchdog interval a manager runs at: the explicit `--progress-sec`
/// knob when armed, else the 5 s default when `--progress` is on, else off.
/// Pure over the global so the choice is unit-testable without arming it.
pub(crate) fn watchdog_interval(progress_on: bool) -> std::time::Duration {
    let explicit = progress_interval();
    if explicit.is_zero() && progress_on {
        DEFAULT_INTERVAL
    } else {
        explicit
    }
}

/// Shared "what is the pipeline doing right now" cell plus a printer thread.
/// A single compile stage can legitimately run for minutes (one package body
/// lowering thousands of constants) with no code point to check a clock —
/// the thread observes the shared cell from the outside instead.
pub(crate) struct CompileWatch {
    shared: std::sync::Arc<std::sync::Mutex<(String, std::time::Instant)>>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl CompileWatch {
    /// Start the printer thread when `interval` is non-zero. The interval is
    /// chosen by the caller (`--progress-sec`, or the default under
    /// `--progress` — see [`LibraryManager::set_progress`]); nothing here
    /// mutates the process-global knob.
    pub(crate) fn start(interval: std::time::Duration) -> Option<Self> {
        if interval.is_zero() {
            return None;
        }
        let shared = std::sync::Arc::new(std::sync::Mutex::new((
            String::new(),
            std::time::Instant::now(),
        )));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let sh = shared.clone();
        let st = stop.clone();
        let handle = std::thread::spawn(move || {
            // Rate limit: `sleep` can return early on a signal, and the stage
            // age would still be past the interval — one line per interval,
            // not one per wake.
            let mut last_print: Option<std::time::Instant> = None;
            while !st.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(interval);
                if st.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let g = sh.lock().unwrap_or_else(|e| e.into_inner());
                if g.0.is_empty() {
                    continue;
                }
                let secs = g.1.elapsed().as_secs_f64();
                let due = last_print.is_none_or(|lp| lp.elapsed() >= interval);
                if secs >= interval.as_secs_f64() && due {
                    eprintln!("hdlsim: still {} for {secs:.0} s", g.0);
                    last_print = Some(std::time::Instant::now());
                }
            }
        });
        Some(Self {
            shared,
            stop,
            handle: Some(handle),
        })
    }

    pub(crate) fn mark(&self, what: String) {
        let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        *s = (what, std::time::Instant::now());
    }

    /// Note the end of the marked operation: the stage goes empty and the
    /// printer goes silent until the next mark.
    pub(crate) fn clear(&self) {
        self.mark(String::new());
    }

    pub(crate) fn end(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchdog_start_is_gated_by_the_interval() {
        assert!(CompileWatch::start(std::time::Duration::ZERO).is_none());
        let mut w = CompileWatch::start(std::time::Duration::from_secs(60))
            .expect("non-zero interval must start the watchdog");
        w.end();
    }

    #[test]
    fn watchdog_interval_prefers_the_explicit_knob() {
        // Global interval unset (test processes never arm it): the default
        // applies only when `--progress` is on.
        assert_eq!(
            watchdog_interval(true),
            DEFAULT_INTERVAL,
            "--progress alone must arm the 5 s default"
        );
        assert_eq!(
            watchdog_interval(false),
            std::time::Duration::ZERO,
            "no --progress and no --progress-sec: watchdog off"
        );
    }
}
