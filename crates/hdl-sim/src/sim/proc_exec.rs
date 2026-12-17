//! The frame-stack machine: activating queued processes, running their
//! explicit frame stacks (`exec_frames`), and the loop markers that
//! `break`/`continue` reshape. Statements themselves are interpreted by
//! `sim/stmt_exec.rs`; this module owns the activation and resume flow.
//!
//! Frames reference the statement arena (`sim/stmt_arena.rs`) by list id +
//! program counter and own no statement trees — entering a block, branch,
//! or loop iteration is an integer push. (The machine used to deep-clone
//! statement bodies — whole loop bodies per iteration, process bodies per
//! re-activation — which profiling showed as roughly half of all wall time
//! spent in malloc/free/drop.)
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::{truthy, Control, Ev, Frame, Simulator, StmtMeta};
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::fmt_time;
use hdl_ir::{Edge, ProcKind, Sens, Stmt};
use hdl_syntax::expect_invariant;

/// What to do next, decided by peeking at the top frame without holding
/// a borrow across `exec_stmt`.
enum Act {
    /// Run the statement at an arena position — the top block frame's
    /// list id with its program counter (already advanced).
    Exec {
        list: u32,
        pc: u32,
    },
    ForStep,
    ForTest,
    RepeatTest,
    /// Top frame is a `wait until` check: a wake arrived (an edge —
    /// a timeout wake pops the frame first, in `wait_timeout`).
    WaitCheck,
}

impl Simulator {
    /// Queue a process to run, at most once: never if it is already queued or
    /// parked. Without this, several sensitivity signals changing in one delta
    /// would queue the process several times and re-run its body repeatedly.
    pub(super) fn activate(&mut self, pid: u32) {
        // Parallel mode: foreign processes never run in this partition.
        if !self.owns_proc(pid) {
            return;
        }
        if self.in_active[pid as usize] || self.parked[pid as usize] {
            if self.trace_on {
                self.trace(format!(
                    "activate {} skipped (in active={}, parked={})",
                    self.flat.procs[pid as usize].origin,
                    self.in_active[pid as usize],
                    self.parked[pid as usize]
                ));
            }
            return;
        }
        if self.trace_on {
            self.trace(format!("activate {}", self.flat.procs[pid as usize].origin));
        }
        self.in_active[pid as usize] = true;
        self.active.push_back(pid);
    }

    /// A `wait until ... for T` timeout expired. Pop the process's check
    /// frame and resume it — regardless of the condition (LRM 8.1). If the
    /// wake token does not match, the process already resumed from an earlier
    /// identical wait (or finished): ignore the stale event.
    pub(super) fn wait_timeout(&mut self, pid: u32, gen: u64) {
        let matches = matches!(
            self.proc_rt[pid as usize].frames.last(),
            Some(Frame::WaitUntilCheck { gen: g, .. }) if *g == gen
        );
        if !matches {
            return;
        }
        if self.trace_on {
            self.trace(format!(
                "{}: wait until timeout fired",
                self.flat.procs[pid as usize].origin
            ));
        }
        if self.proc_watch.any {
            self.note_wake(pid, "timeout".to_string());
        }
        self.proc_rt[pid as usize].frames.pop();
        self.unpark(pid);
        self.activate(pid);
    }

    pub(super) fn run_proc(&mut self, pid: u32) {
        self.proc_steps = 0; // per-activation budget (see exec_frames)
        self.fn_calls.set(0); // per-activation function-call budget
        self.fn_steps.set(0); // per-activation statement budget (see FnRunner::exec)
        self.last_proc = Some(pid);
        self.cur_proc = Some(pid);
        if self.proc_watch.any && self.proc_watch.mask[pid as usize] {
            self.watch_proc_activate(pid);
        }
        {
            // An activation starting with empty frames re-enters the
            // process body at its root — an id push, not a body clone
            // (every `always` re-run lands here).
            let root = self.proc_roots[pid as usize];
            let rt = &mut self.proc_rt[pid as usize];
            if rt.frames.is_empty() {
                rt.frames.push(Frame::block(root));
            }
        }
        // Break/Continue are consumed inside exec_frames; if one ever
        // escapes (no enclosing loop), treat it as process end. Every
        // control outcome ends this process's activation, so this is a
        // plain match, not a retry loop.
        match self.exec_frames(pid) {
            Control::Done | Control::Break(_) | Control::Continue(_) => self.end_activation(pid),
            Control::Suspend(at) => self.push_time_event(at, Ev::Resume(pid)),
            Control::Wait => {} // parked (see self.parked) until an edge
        }
        self.cur_proc = None;
    }

    /// Post-body bookkeeping of a finishing process activation: an `always`
    /// re-parks on its sensitivity (or re-runs at once when bare).
    fn end_activation(&mut self, pid: u32) {
        if self.flat.procs[pid as usize].kind == ProcKind::Always {
            // `always @(sens) stmt` ≡ `forever begin @(sens); stmt end`:
            // after the body completes, park until the next event.
            // A bare `always` (no event list) re-runs immediately.
            match &self.flat.procs[pid as usize].sens {
                Sens::List(es) if !es.is_empty() => self.park_declared(pid),
                Sens::All => self.park_declared(pid),
                _ => self.activate(pid),
            }
        }
    }

    fn exec_frames(&mut self, pid: u32) -> Control {
        // The arena list currently being executed, detached once per list
        // (see the `Act::Exec` arm): `Some((list id, its handle))`. Cloning
        // the handle bumps the list's two `Rc`s — once per list, not once
        // per statement.
        let mut cached: Option<(u32, super::StmtList)> = None;
        loop {
            // Per-activation interpreter-step budget: a `loop`/`while` whose
            // body never waits would otherwise spin inside this loop forever —
            // no scheduler guard (delta limit, --max-time) can fire because
            // control never returns to `pump`. Modelsim reports the same
            // condition as "iteration limit". --max-proc-steps lowers
            // the budget (tests, CI); read once at construction.
            self.proc_steps += 1;
            if self.proc_steps > self.max_proc_steps {
                self.report_step_limit(pid);
                return Control::Done;
            }
            let n = self.proc_rt[pid as usize].frames.len();
            if n == 0 {
                return Control::Done;
            }
            if self.trace_frames {
                self.trace_frame_stack(pid);
            }
            let Some(action) = self.next_frame_action(pid, n) else {
                continue;
            };
            match action {
                Act::Exec { list, pc } => {
                    // Detach the arena list so the statement and its meta
                    // borrow nothing across `exec_stmt`'s `&mut self` calls.
                    // The detached `Rc` lives in this activation's loop-local
                    // cache and is re-cloned only when execution crosses to a
                    // different list — straight-line blocks and loop bodies
                    // reuse it statement after statement (cloning per
                    // statement was ~15% of sampled simulate time: two
                    // refcount bumps per executed statement).
                    if !matches!(&cached, Some((id, _)) if *id == list) {
                        cached = Some((list, self.stmt_lists[list as usize].clone()));
                    }
                    let (_, sl) = expect_invariant!(cached.as_ref(), "list handle set above");
                    let s = &sl.stmts[pc as usize];
                    let m = &sl.meta[pc as usize];
                    if let Some(c) = self.exec_stmt_result(pid, s, m) {
                        return c;
                    }
                }
                Act::ForStep => self.frame_for_step(pid, n),
                Act::ForTest => self.frame_for_test(pid, n),
                Act::RepeatTest => self.frame_repeat_test(pid, n),
                Act::WaitCheck => {
                    if let Some(c) = self.wait_check_wake(pid) {
                        return c;
                    }
                }
            }
        }
    }

    /// Map one executed statement's `Control` onto the frame loop: `None`
    /// keeps executing frames, `Some(c)` returns `c` to `run_proc`.
    fn exec_stmt_result(&mut self, pid: u32, s: &Stmt, m: &StmtMeta) -> Option<Control> {
        match self.exec_stmt(pid, s, m) {
            Control::Done => {
                // `$finish`/`std.env.finish` stop the process here —
                // statements after the call in this activation do not
                // run. Clear the frames so the process does not
                // resume into the rest of its body.
                if self.finished || self.stopped {
                    self.proc_rt[pid as usize].frames.clear();
                    return Some(Control::Done);
                }
                // Integer div/mod/rem by zero (LRM 7.2.1 hard error):
                // stop the run with a diagnostic.
                if self.math_fault.get() {
                    self.math_fault.set(false);
                    self.proc_rt[pid as usize].frames.clear();
                    self.emit(SimEvent::Message {
                        scope: self.cur_scope(),
                        text: format!(
                            "error: integer division by zero at t={} — simulation stopped\n",
                            fmt_time(self.time)
                        ),
                        time_fs: self.time,
                        span: self.cur_span,
                        severity: Some(MessageSeverity::Error),
                    });
                    self.stopped = true;
                    self.error_stopped = true;
                    return Some(Control::Done);
                }
                None
            }
            Control::Suspend(at) => Some(Control::Suspend(at)),
            Control::Wait => Some(Control::Wait),
            Control::Break(depth) => {
                self.pop_to_loop_marker(pid, depth);
                None
            }
            Control::Continue(depth) => {
                self.rewind_to_loop_body(pid, depth);
                None
            }
        }
    }

    /// Edge wake on the top `wait until` check frame: proceed (`None`) or
    /// re-park and stay suspended (`Some(Control::Wait)`).
    fn wait_check_wake(&mut self, pid: u32) -> Option<Control> {
        // Reached only on an edge wake — a timeout wake pops the
        // frame before resuming (see `wait_timeout`). LRM 8.1:
        // re-check the condition; proceed on true/absent, re-park
        // on false. The original timeout event stays queued and
        // still fires if the re-park lasts until the deadline.
        let (proceed, edges) = self.wait_check_state(pid);
        if self.trace_on {
            self.trace(format!(
                "{}: wake, cond {} -> {}",
                self.flat.procs[pid as usize].origin,
                if proceed { "true" } else { "false" },
                if proceed { "proceed" } else { "re-park" }
            ));
        }
        if proceed {
            self.proc_rt[pid as usize].frames.pop();
            return None;
        }
        let parked = edges.clone();
        self.park(pid, parked);
        Some(Control::Wait)
    }

    /// The runaway-process-step diagnostic: the process loops without
    /// waiting (e.g. `loop`/`while` with no `wait`).
    fn report_step_limit(&mut self, pid: u32) {
        let origin = self.flat.procs[pid as usize].origin.clone();
        let budget = if self.max_proc_steps % 1_000_000 == 0 {
            format!("{}M", self.max_proc_steps / 1_000_000)
        } else {
            format!("{}", self.max_proc_steps)
        };
        self.emit(SimEvent::Message {
            scope: self.cur_scope(),
            text: format!(
                "error: process step limit exceeded ({} interpreter steps in one activation) at t={} — process '{origin}' loops without waiting (e.g. `loop`/`while` with no `wait`); simulation stopped\n",
                budget,
                fmt_time(self.time)
            ),
            time_fs: self.time,
            span: self.cur_span,
            severity: Some(MessageSeverity::Error),
        });
        self.stopped = true;
        self.error_stopped = true;
    }

    /// Decide the next action from the top frame: advance a block frame's
    /// program counter (statements are read from the arena, never moved —
    /// a frame's list is immutable and re-readable), or resolve a loop/wait
    /// marker. `None` = the block frame was exhausted and popped; the
    /// caller continues the loop.
    fn next_frame_action(&mut self, pid: u32, n: usize) -> Option<Act> {
        // Extract the proc-call completion info first, then drop the borrow.
        let mut finished_proc: Option<super::proc_copyback::ProcCallDone> = None;
        let action: Option<Act> = {
            let rt = &mut self.proc_rt[pid as usize];
            match &mut rt.frames[n - 1] {
                Frame::Block { list, pc } => {
                    if (*pc as usize) >= self.stmt_lists[*list as usize].stmts.len() {
                        rt.frames.pop();
                        if matches!(rt.frames.last(), Some(Frame::ProcCall { .. })) {
                            if let Some(Frame::ProcCall {
                                modes,
                                classes,
                                args,
                                ..
                            }) = rt.frames.pop()
                            {
                                let locals = rt.locals_stack.pop().unwrap_or_default();
                                finished_proc = Some(super::proc_copyback::ProcCallDone {
                                    modes,
                                    classes,
                                    args,
                                    locals,
                                });
                            }
                        }
                        None
                    } else {
                        let act = Act::Exec {
                            list: *list,
                            pc: *pc,
                        };
                        *pc += 1;
                        Some(act)
                    }
                }
                Frame::ForIter { after_body, .. } => {
                    if *after_body {
                        *after_body = false;
                        Some(Act::ForStep)
                    } else {
                        Some(Act::ForTest)
                    }
                }
                Frame::RepeatIter {
                    remaining,
                    after_body,
                    ..
                } => {
                    if *after_body {
                        *remaining -= 1;
                        *after_body = false;
                    }
                    Some(Act::RepeatTest)
                }
                Frame::WaitUntilCheck { .. } => Some(Act::WaitCheck),
                Frame::ProcCall { .. } => {
                    rt.frames.pop();
                    rt.locals_stack.pop();
                    None
                }
            }
        };
        // Do copy-back after the borrow is released.
        if let Some(super::proc_copyback::ProcCallDone {
            modes,
            classes,
            args,
            locals,
        }) = finished_proc
        {
            // If there's a caller procedure still on the locals stack, pass
            // its locals so nested inout/out copy-back writes to the caller's
            // frame slots, not flat signals.
            let caller_locals = self.proc_rt[pid as usize].locals_stack.last_mut();
            match caller_locals {
                Some(cl) => {
                    let mut caller = std::mem::take(cl);
                    self.copy_back_formals(&modes, &classes, &args, &locals, Some(&mut caller));
                    if let Some(top) = self.proc_rt[pid as usize].locals_stack.last_mut() {
                        *top = caller;
                    }
                }
                None => {
                    self.copy_back_formals(&modes, &classes, &args, &locals, None);
                }
            }
        }
        action
    }

    /// `break;`: pop frames up to and including the innermost loop marker.
    /// `break depth`: pop frames through `depth` loop markers (1 = the
    /// innermost). Fewer enclosing loops than requested (kernel IR
    /// inconsistency) empties the frame stack — the process restarts its
    /// body, as the old no-enclosing-loop fallback did.
    fn pop_to_loop_marker(&mut self, pid: u32, depth: u32) {
        let rt = &mut self.proc_rt[pid as usize];
        let mut left = depth.max(1);
        while let Some(f) = rt.frames.last() {
            let is_loop = matches!(f, Frame::ForIter { .. } | Frame::RepeatIter { .. });
            rt.frames.pop();
            if is_loop {
                left -= 1;
                if left == 0 {
                    break;
                }
            }
        }
    }

    /// `continue depth`: pop frames above the `depth`-th enclosing loop
    /// marker and run its step / next iteration.
    fn rewind_to_loop_body(&mut self, pid: u32, depth: u32) {
        let rt = &mut self.proc_rt[pid as usize];
        let mut left = depth.max(1);
        let mut i = rt.frames.len();
        while i > 0 {
            i -= 1;
            if matches!(
                rt.frames[i],
                Frame::ForIter { .. } | Frame::RepeatIter { .. }
            ) {
                left -= 1;
                if left == 0 {
                    if let Frame::ForIter { after_body, .. }
                    | Frame::RepeatIter { after_body, .. } = &mut rt.frames[i]
                    {
                        *after_body = true;
                    }
                    break;
                }
            }
        }
        rt.frames.truncate(i + 1);
    }

    /// Run the loop step in its own block frame above the marker: the step
    /// statement's arena list, pushed as an id — no clone per iteration.
    fn frame_for_step(&mut self, pid: u32, n: usize) {
        let step = match &self.proc_rt[pid as usize].frames[n - 1] {
            Frame::ForIter { step, .. } => *step,
            _ => unreachable!("dispatch reads the top frame it came from"),
        };
        self.proc_rt[pid as usize].frames.push(Frame::block(step));
    }

    fn frame_repeat_test(&mut self, pid: u32, n: usize) {
        let (remaining, body) = match &self.proc_rt[pid as usize].frames[n - 1] {
            Frame::RepeatIter {
                remaining, body, ..
            } => (*remaining, *body),
            _ => unreachable!("dispatch reads the top frame it came from"),
        };
        let rt = &mut self.proc_rt[pid as usize];
        if remaining > 0 {
            if let Frame::RepeatIter { after_body, .. } = &mut rt.frames[n - 1] {
                *after_body = true;
            }
            rt.frames.push(Frame::block(body));
        } else {
            rt.frames.pop();
        }
    }

    fn frame_for_test(&mut self, pid: u32, n: usize) {
        let (cond, body) = match &self.proc_rt[pid as usize].frames[n - 1] {
            Frame::ForIter { cond, body, .. } => (cond.clone(), *body),
            _ => unreachable!("dispatch reads the top frame it came from"),
        };
        let c = self.eval_expr(&cond, None);
        let rt = &mut self.proc_rt[pid as usize];
        if truthy(&c) {
            if let Frame::ForIter { after_body, .. } = &mut rt.frames[n - 1] {
                *after_body = true;
            }
            rt.frames.push(Frame::block(body));
        } else {
            rt.frames.pop();
        }
    }

    /// LRM 8.1 wake state of the top `wait until` check frame: whether the
    /// (re-evaluated) condition lets the process proceed, and the edges to
    /// re-park on when it does not.
    fn wait_check_state(&mut self, pid: u32) -> (bool, Vec<Edge>) {
        match self.proc_rt[pid as usize].frames.last() {
            Some(Frame::WaitUntilCheck { cond, edges, .. }) => (
                match cond {
                    None => true,
                    Some(c) => truthy(&self.eval_expr(c, None)),
                },
                edges.clone(),
            ),
            _ => (true, Vec::new()),
        }
    }
}

impl Simulator {
    /// `--trace-frames`: dump one process's frame stack for debugging the
    /// frame machine (wait-in-procedure, loop markers, ProcCall frames).
    pub(crate) fn trace_frame_stack(&self, pid: u32) {
        let rt = &self.proc_rt[pid as usize];
        let frames: Vec<String> = rt
            .frames
            .iter()
            .map(|f| match f {
                Frame::Block { list, pc } => format!("Block(l{list},pc{pc})"),
                Frame::ForIter { after_body, .. } => {
                    format!("ForIter({})", if *after_body { "step" } else { "test" })
                }
                Frame::RepeatIter { remaining, .. } => format!("Repeat({remaining})"),
                Frame::WaitUntilCheck { .. } => "WaitUntil".to_string(),
                Frame::ProcCall { fi, .. } => format!("ProcCall(fi{fi})"),
            })
            .collect();
        eprintln!(
            "FRAMES t={}fs pid={} locals={} [{}]",
            self.time,
            pid,
            rt.locals_stack.len(),
            frames.join(" ")
        );
    }
}
