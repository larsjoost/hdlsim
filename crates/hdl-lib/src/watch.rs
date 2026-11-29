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
    pub(crate) fn start() -> Option<Self> {
        let interval = progress_interval();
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
                if secs >= interval.as_secs_f64() {
                    eprintln!("hdlsim: still {} for {secs:.0} s", g.0);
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

    pub(crate) fn end(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
