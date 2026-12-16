//! Run-control installation and checks: stop/interrupt flags, the wall
//! budget, execution-trace arming, and the runaway budgets. Pure field
//! setters plus the one hot-path gate (`stop_requested`); split out of
//! `sim.rs` to keep the kernel struct file focused on state.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::Simulator;

impl Simulator {
    /// Install an external stop flag (e.g. the live wave window's Stop
    /// button): when set, `run` finishes at the next loop iteration.
    pub fn set_stop_flag(&mut self, flag: std::sync::Arc<std::sync::atomic::AtomicBool>) {
        self.stop_flag = Some(flag);
    }

    /// Install an external interrupt flag (SIGINT/SIGTERM): when set, the run
    /// stops with a location dump (see [`Self::where_am_i`]) and exits with
    /// `rc` — an agent (or human) staring at a hung run gets file:line of
    /// the active process and the function chain instead of a bare kill.
    pub fn set_interrupt_flag(
        &mut self,
        flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
        rc: i32,
    ) {
        self.interrupt_flag = Some(flag);
        self.interrupt_rc = rc;
    }

    /// Wall-clock budget for the whole run (`--max-wall`): on expiry the run
    /// stops like an interrupt, with exit code 124 (timeout convention).
    pub fn set_wall_budget(&mut self, budget: std::time::Duration) {
        self.wall_budget = Some(budget);
    }

    /// Arm the execution traces (`--trace`, `--trace-dispatch`,
    /// `--trace-picked`, `--trace-calls`): scheduler wait/wake lines on
    /// stderr, overloaded-procedure dispatch picks, picked overload body
    /// dumps, and call-tree roots. Armed before the run; environment
    /// variables have no spell check, so these are explicit options.
    pub fn set_trace(&mut self, scheduler: bool, dispatch: bool, picked: bool, calls: bool) {
        self.trace_on = scheduler;
        self.trace_dispatch = dispatch;
        self.trace_picked = picked;
        self.trace_calls = calls;
    }

    /// `--trace-frames`: dump the process frame stack each exec_frames step.
    pub fn set_trace_frames(&mut self, on: bool) {
        self.trace_frames = on;
    }

    /// Interpreter steps per process activation (`--max-proc-steps`,
    /// default 100M): the runaway-loop budget.
    pub fn set_max_proc_steps(&mut self, n: u64) {
        self.max_proc_steps = n;
    }

    /// User function/procedure nesting depth (`--max-func-depth`,
    /// default 200): the runaway-recursion guard.
    pub fn set_max_func_depth(&mut self, n: usize) {
        self.max_func_depth = n;
    }

    /// Function calls per process activation (`--max-fn-calls`,
    /// default 100M): catches loops whose body only calls functions.
    pub fn set_max_fn_calls(&mut self, n: u64) {
        self.max_fn_calls = n;
    }

    /// `--no-abort-on-failure`: severity failures are recorded (and fail
    /// the run's exit code) but no longer stop the simulation.
    pub fn set_no_abort_on_failure(&mut self, on: bool) {
        self.no_abort_on_failure = on;
    }

    /// (reason, exit code) when the run ended via signal or wall budget.
    pub fn interrupt_info(&self) -> Option<(String, i32)> {
        self.interrupt_info.clone()
    }

    /// Cheap gate for hot loops (process bodies, fixpoint sweeps, event
    /// batches): break and let the pump report the location.
    pub fn stop_requested(&self) -> bool {
        if let Some(f) = &self.interrupt_flag {
            if f.load(std::sync::atomic::Ordering::Relaxed) {
                return true;
            }
        }
        if let Some(f) = &self.stop_flag {
            if f.load(std::sync::atomic::Ordering::Relaxed) {
                return true;
            }
        }
        if let Some(budget) = self.wall_budget {
            if self.wall_start.get().is_some_and(|s| s.elapsed() >= budget) {
                return true;
            }
        }
        false
    }
}
