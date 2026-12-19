//! The main event loop: `run`/`run_until` drive the pump, which drains the
//! active queue, applies the NBA region, converges the continuous assigns,
//! and advances time — bounded by the delta-cycle budget, the interrupt
//! flags, the wall-clock budget, and the memory guard. Also the location
//! services (`where_am_i`, `cur_scope`) shared by the interrupt dump and
//! the progress heartbeat.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::nba_merge::{NbaGroup, NbaPlan, NbaTxn};
use super::stop;
use super::{Ev, Simulator};
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::elab::FlatSigId;
use hdl_ir::fmt_time;
use hdl_ir::{ProcKind, Sens};
use hdl_syntax::source::Span;

/// One `pump_step` outcome (see [`Simulator::pump_step`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// More work at the current timestamp; step again.
    Again,
    /// The timestamp quiesced; the next local time event is at `u64`.
    Settled(u64),
    /// The timestamp quiesced and no local time event remains within the
    /// budget. The serial pump stops here; the lockstep parallel driver
    /// keeps the partition alive (a boundary delivery may still wake it).
    Empty,
    /// Terminal state or guard fired; the run is over.
    Done,
}

impl Simulator {
    /// Run until `$finish`, until `max_time_fs`, or until no events remain.
    pub fn run(&mut self, max_time_fs: u64) {
        self.ensure_started();
        self.pump(max_time_fs, false);
    }

    /// Incremental run: advance until `target_fs`, `$finish`, or no events
    /// remain — whichever comes first. Safe to call repeatedly (used by
    /// `hdlsim do` for `run 100ns` steps); reaching the target just pauses,
    /// it does not stop the simulation.
    pub fn run_until(&mut self, target_fs: u64) {
        self.ensure_started();
        let target = target_fs.max(self.time);
        self.pump(target, true);
    }

    pub(super) fn ensure_started(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        self.emit(SimEvent::TimeAdvance { time_fs: 0 });
        // Schedule initial processes, plus `always` blocks that wait on no
        // explicit event list: bare `always` (empty list) and `always @*`
        // both execute once at t=0 per the LRM.
        let start_now: Vec<u32> = self
            .flat
            .procs
            .iter()
            .enumerate()
            .filter_map(|(pid, p)| {
                let start = match (&p.kind, &p.sens) {
                    (ProcKind::Initial, _) => true,
                    (ProcKind::Always, Sens::All) => true,
                    (ProcKind::Always, Sens::List(es)) => es.is_empty() || p.initial,
                };
                start.then_some(pid as u32)
            })
            .collect();
        for pid in start_now {
            if self.proc_watch.any {
                self.note_wake(pid, "initial".to_string());
            }
            self.activate(pid);
        }
        self.eval_assigns_fixpoint();
    }

    /// Instance path of the active process's enclosing scope — `None` at
    /// the top level, under the concurrent-assign sentinel, or between
    /// events. Matches the signal-name prefix of the same scope.
    pub(super) fn cur_scope(&self) -> Option<String> {
        let proc = self
            .cur_proc
            .and_then(|p| self.flat.procs.get(p as usize))?;
        (!proc.scope.is_empty()).then(|| proc.scope.clone())
    }

    /// Emit a severity-carrying report/assert message, tagged with the
    /// active process's instance scope (transcript renders `(at path)`).
    pub(super) fn emit_severity_message(
        &mut self,
        text: String,
        span: Option<Span>,
        severity: MessageSeverity,
    ) {
        self.emit(SimEvent::Message {
            text,
            time_fs: self.time,
            span,
            severity: Some(severity),
            scope: self.cur_scope(),
        });
    }

    /// Human-readable "where is the simulator right now": current time, the
    /// active process origin (file:line), and the live function call chain.
    /// Shared by the interrupt dump and the progress heartbeat.
    pub(super) fn where_am_i(&self) -> String {
        let proc_desc = match self.cur_proc {
            Some(p) if (p as usize) < self.flat.procs.len() => {
                let proc = &self.flat.procs[p as usize];
                let scope = if proc.scope.is_empty() {
                    String::new()
                } else {
                    format!("{} ", proc.scope)
                };
                format!("in {scope}{}", proc.origin)
            }
            // eval_assigns_fixpoint runs assigns under a sentinel proc id.
            Some(_) if self.fix_sweep > 0 => format!(
                "in concurrent assign sweep #{}, {} of {} assigns changed in the last pass",
                self.fix_sweep,
                self.fix_changed,
                self.flat.assigns.len()
            ),
            Some(_) => "in concurrent assign sweep".to_string(),
            // Between events: nothing is executing right now — name the most
            // recently dispatched process instead.
            None => match self.last_proc {
                Some(p) if (p as usize) < self.flat.procs.len() => {
                    format!("after {}", self.flat.procs[p as usize].origin)
                }
                _ => "before the first process ran".to_string(),
            },
        };
        let stack = self.fn_stack.borrow();
        let chain = if stack.is_empty() {
            String::new()
        } else {
            format!(
                ", in function {}",
                stack
                    .iter()
                    .rev()
                    .take(8)
                    .rev()
                    .map(|i| self.flat.functions[*i].name.clone())
                    .collect::<Vec<_>>()
                    .join(" > ")
            )
        };
        format!("t={}, {}{}", fmt_time(self.time), proc_desc, chain)
    }

    /// End the run from the interrupt flag or the wall budget: emit the
    /// location dump as a transcript message and record the exit code.
    fn stop_for_interrupt(&mut self, reason: &str, rc: i32) {
        self.emit(SimEvent::Message {
            scope: self.cur_scope(),
            text: format!(
                "error: simulation {} at {} — simulation stopped\n",
                reason,
                self.where_am_i()
            ),
            time_fs: self.time,
            span: self.cur_span,
            severity: Some(MessageSeverity::Error),
        });
        self.interrupt_info = Some((reason.to_string(), rc));
        self.stopped = true;
        self.note_stop(stop::StopReason::Interrupt);
    }

    fn pump(&mut self, max_time_fs: u64, soft: bool) {
        // Delta cycles since the last time advance: a design whose processes
        // or assigns keep re-triggering without time moving would otherwise
        // loop forever (time-based limits like --max-time cannot see it).
        let mut delta_count: u64 = 0;
        self.progress_arm(max_time_fs, soft);
        loop {
            match self.pump_step(max_time_fs, soft, &mut delta_count) {
                Step::Again => {}
                Step::Settled(t) => match self.advance_time(t, delta_count) {
                    Some(dc) => delta_count = dc,
                    None => break,
                },
                Step::Empty => break,
                Step::Done => break,
            }
        }
        self.finish_pump();
    }

    /// One pump-loop iteration, factored out so the lockstep parallel driver
    /// (`sim/par.rs`) can step each partition with barriers in between.
    /// `Again` = more work at the current timestamp, `Settled(t)` = the
    /// timestamp quiesced and the next local event is at `t`, `Done` = the
    /// run is over (terminal state or guard).
    pub(super) fn pump_step(
        &mut self,
        max_time_fs: u64,
        soft: bool,
        delta_count: &mut u64,
    ) -> Step {
        if self.pump_latch_gate() {
            return Step::Done;
        }
        *delta_count += 1;
        self.delta_no = *delta_count;
        // One pump iteration ≈ half a VHDL delta: updates are applied in
        // this iteration, woken processes run in the next. The epoch
        // never resets (unlike `delta_count`), so edge currency stamps
        // stay comparable across time advances.
        self.delta_epoch += 1;
        if self.pump_stop_gate(*delta_count) {
            return Step::Done;
        }
        self.maybe_heartbeat();
        self.progress_wall_tick();
        self.drain_active();
        if self.finished || self.stopped {
            return Step::Done;
        }
        if self.apply_nba_region() {
            return Step::Again;
        }
        if self.eval_assigns_fixpoint() {
            return Step::Again; // assigns scheduled processes into active
        }
        if !self.monitor.is_empty() {
            self.check_monitors();
        }
        if !self.active.is_empty() {
            return Step::Again;
        }
        // The timestamp has settled: drain done, scheduled assigns and
        // the fixpoint applied, no runnable processes left.
        if self.watch_snapshots && !self.watch.is_empty() {
            self.watch_snapshot();
        }
        // Advance time to the next event.
        let next = self.time_events.keys().next().copied();
        if !self.examine_rules.is_empty() {
            self.examine_settle(next);
        }
        self.pump_settle_next(next, max_time_fs, soft)
    }

    /// The settled-timestamp tail of `pump_step`: advance to the next
    /// event, or stop. The horizon discriminator separates the budget's
    /// normal end (an event beyond `max_time_fs`) from an empty queue
    /// (the stimulus drained — or died — before the horizon).
    fn pump_settle_next(&mut self, next: Option<u64>, max_time_fs: u64, soft: bool) -> Step {
        match next {
            Some(t) if t <= max_time_fs => Step::Settled(t),
            _ => {
                // A recursion-guard latch set while the last processes
                // ran must be reported here: the loop-top check would
                // never run again once the event queue is empty. The
                // slot-spill latch is warning-only: report without
                // changing the flow.
                self.report_slot_spill();
                self.report_no_body_calls();
                let latched = self.report_fn_reports()
                    || self.report_fn_recursion()
                    || self.report_fn_runaway();
                if latched {
                    return Step::Done;
                }
                if !soft {
                    self.note_stop(match next {
                        Some(_) => stop::StopReason::HorizonReached,
                        None => stop::StopReason::EventQueueDrained,
                    });
                    self.emit(SimEvent::Stop { time_fs: self.time });
                    self.stopped = true;
                    return Step::Done;
                }
                Step::Empty
            }
        }
    }

    /// Loop-top gate: terminal states and the latches reported with
    /// `&mut self` available. Returns true when the pump loop must break.
    ///
    /// Fast path: six immutable-borrow emptiness checks (no `take`, no
    /// mutable borrow) — the common case where no guard ever latched costs
    /// a handful of flag loads instead of six `borrow_mut`+`take` round
    /// trips per pump iteration. The draining reports run only when a
    /// latch is actually pending.
    fn pump_latch_gate(&mut self) -> bool {
        if self.finished || self.stopped {
            return true;
        }
        if self.fn_reports.borrow().is_empty()
            && self.fn_recursion.borrow().is_none()
            && self.slot_spill.borrow().is_none()
            && self.loop_guard_hits.borrow().is_empty()
            && self.no_body_calls.borrow().is_empty()
            && self.fn_runaway.borrow().is_none()
        {
            return false;
        }
        // Function recursion latched while evaluating expressions (the
        // guard itself only unwinds with X — reporting needs &mut).
        if self.report_fn_reports() || self.report_fn_recursion() {
            return true;
        }
        self.report_slot_spill();
        self.report_loop_guards();
        self.report_no_body_calls();
        self.report_fn_runaway()
    }

    /// Post-epoch gate: the delta-cycle budget, the interrupt and wall
    /// budgets, and the quiet (live-view Stop) flag. Returns true when the
    /// pump loop must break.
    fn pump_stop_gate(&mut self, delta_count: u64) -> bool {
        if delta_count > 10_000 {
            self.report_delta_limit(delta_count);
            return true;
        }
        if self
            .interrupt_flag
            .as_ref()
            .is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed))
        {
            self.stop_for_interrupt("interrupt received", self.interrupt_rc);
            return true;
        }
        if let Some(budget) = self.wall_budget {
            let start = self.wall_origin();
            if start.elapsed() >= budget {
                // 124: the exit code GNU timeout uses when it kills.
                self.stop_for_interrupt(
                    &format!("wall-time budget of {}s exceeded", budget.as_secs_f64()),
                    124,
                );
                return true;
            }
        }
        if self
            .stop_flag
            .as_ref()
            .is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed))
        {
            self.finished = true;
            self.note_stop(stop::StopReason::Stop);
            return true;
        }
        false
    }

    /// The delta-cycle limit diagnostic: the design keeps producing
    /// zero-delay events with no time advancing.
    fn report_delta_limit(&mut self, delta_count: u64) {
        self.emit(SimEvent::Message {
            scope: self.cur_scope(),
            text: format!(
                "error: delta-cycle limit exceeded ({} iterations without time advance) at t={} — the design keeps producing zero-delay events (e.g. `wait for 0 ns` in a loop, or processes re-triggering each other with no delay); simulation stopped\n",
                delta_count, fmt_time(self.time)
            ),
            time_fs: self.time,
            span: self.cur_span,
            severity: Some(MessageSeverity::Error),
            });
        self.stopped = true;
        self.error_stopped = true;
        self.note_stop(stop::StopReason::InternalGuard(
            "delta-cycle limit exceeded",
        ));
    }

    /// Run every queued process once, heartbeating inside large batches and
    /// stopping on the zero-delay re-activation loop guard.
    fn drain_active(&mut self) {
        let mut drain_guard = 0u64;
        while let Some(pid) = self.active.pop_front() {
            self.in_active[pid as usize] = false;
            drain_guard += 1;
            if drain_guard > 1_000_000 {
                self.report_zero_delay_loop();
                break;
            }
            // A single pass over a large activation batch can run for
            // minutes — report progress from inside it too.
            if drain_guard % 4096 == 0 {
                self.maybe_heartbeat();
            }
            self.run_proc(pid);
            if self.finished || self.stopped {
                break;
            }
        }
    }

    /// The zero-delay process-loop diagnostic: the design keeps re-running
    /// a process with no time passing.
    fn report_zero_delay_loop(&mut self) {
        self.emit(SimEvent::Message {
            scope: self.cur_scope(),
            text: format!(
                "error: zero-delay process loop detected at t={} — the design keeps re-running a process with no time passing; rerun with --trace to see the activation cycle; simulation stopped\n",
                fmt_time(self.time)
            ),
            time_fs: self.time,
            span: self.cur_span,
            severity: Some(MessageSeverity::Error),
            });
        self.stopped = true;
        self.error_stopped = true;
        self.note_stop(stop::StopReason::InternalGuard("zero-delay process loop"));
    }

    /// Apply the collected NBA writes (whole-signal and part-select/memory),
    /// keeping the writer's proc id for driver tracing. Returns true when a
    /// region was applied (the pump restarts its iteration).
    ///
    /// Same-delta merge (LRM 8.4.1 projected waveforms, see
    /// `sim/nba_merge.rs`): consecutive transactions from one driver on one
    /// flat signal fold into one signal update — a later transaction
    /// replaces earlier ones over the range it covers, so the last
    /// transaction scheduled for each element wins and superseded
    /// intermediates are never observable. Other shapes and other drivers'
    /// transactions apply in schedule order between the merged groups.
    pub(super) fn apply_nba_region(&mut self) -> bool {
        if self.nba.is_empty() {
            return false;
        }
        let saved_in_nba = self.in_nba.replace(true);
        let batch = std::mem::take(&mut self.nba);
        let mut open: Option<NbaGroup> = None;
        for (n, txn) in batch.into_iter().enumerate() {
            if self.stop_requested() {
                break;
            }
            match self.nba_plan(txn) {
                NbaPlan::Fold { drv, sig, overlay } => self.nba_fold(&mut open, drv, sig, overlay),
                NbaPlan::Whole(sig, v, drv) => {
                    self.nba_flush(&mut open);
                    self.cur_proc = drv;
                    self.apply_whole_assign(sig, v);
                }
                NbaPlan::Target(lhs, v, drv) => {
                    self.nba_flush(&mut open);
                    self.cur_proc = drv;
                    self.assign_to(&lhs, v, None);
                }
            }
            // A large scheduled batch can run for minutes; report
            // progress from inside it (the pump-top checks only run
            // between batches).
            if n % 4096 == 4095 {
                self.maybe_heartbeat();
            }
        }
        self.nba_flush(&mut open);
        self.cur_proc = None;
        self.in_nba.set(saved_in_nba);
        true
    }

    /// Queue one event at `t`, reusing a recycled per-timestamp list when
    /// the pool has one (see `ev_pool`).
    pub(super) fn push_time_event(&mut self, t: u64, ev: Ev) {
        match self.time_events.entry(t) {
            std::collections::btree_map::Entry::Occupied(mut o) => o.get_mut().push(ev),
            std::collections::btree_map::Entry::Vacant(v) => {
                let mut list = self.ev_pool.pop().unwrap_or_default();
                list.push(ev);
                v.insert(list);
            }
        }
    }

    /// VHDL LRM 8.4 waveform update for a new delayed transaction from the
    /// same driver (`sig` + `proc`) at `new_time` with delay `delay`:
    /// delete all pending `Ev::Nba` events for that driver at or after
    /// `new_time` (both inertial and transport), and for inertial also
    /// delete pending transactions in the rejection window
    /// `[new_time - delay, new_time)` (pulse rejection).
    pub(super) fn delete_pending_nba(
        &mut self,
        sig: FlatSigId,
        new_time: u64,
        delay: u64,
        proc: Option<u32>,
    ) {
        let window_start = new_time.saturating_sub(delay);
        for (_t, evs) in self.time_events.range_mut(window_start..) {
            evs.retain(|ev| !matches!(ev, Ev::Nba(s, _, p) if *s == sig && *p == proc));
        }
    }

    /// Advance to the settled timestamp `t` and dispatch its events.
    /// Returns the new delta-cycle budget, or `None` when the memory guard
    /// stopped the run (the events at `t` stay queued, as before).
    pub(super) fn advance_time(&mut self, t: u64, mut delta_count: u64) -> Option<u64> {
        // Only a real advance resets the delta budget: same-time
        // event batches (delta cycles, `wait for 0 ns` loops) must
        // keep counting, or a process that keeps scheduling events
        // at one timestamp would spin forever.
        if t > self.time {
            delta_count = 0;
            // `last_advance` only feeds the "still running" heartbeat —
            // skip the clock read entirely when the heartbeat is off (the
            // default): it ran once per time advance, i.e. twice per clock
            // cycle on clocked designs.
            if !super::progress::progress_interval().is_zero() {
                self.last_advance = Some(std::time::Instant::now());
            }
        }
        self.time = t;
        self.emit(SimEvent::TimeAdvance { time_fs: t });
        self.progress_tick();
        if !self.check_mem() {
            return None;
        }
        let mut evs = self.time_events.remove(&t).unwrap_or_default();
        for ev in evs.drain(..) {
            match ev {
                Ev::Resume(pid) => {
                    if self.proc_watch.any {
                        self.note_wake(pid, "time".to_string());
                    }
                    self.activate(pid);
                }
                Ev::WaitTimeout(pid, gen) => self.wait_timeout(pid, gen),
                Ev::Nba(sig, v, drv) => self.nba.push(NbaTxn::Nba(sig, v, drv)),
                Ev::NbaExpr(lhs, v, drv) => self.nba.push(NbaTxn::NbaExpr(lhs, v, drv)),
            }
        }
        // Recycle the emptied list instead of freeing it (bounded pool).
        if self.ev_pool.len() < 4096 {
            self.ev_pool.push(evs);
        }
        Some(delta_count)
    }

    /// Terminal bookkeeping after the loop: the Finish event and the
    /// one-shot on_finish notification to observers.
    pub(super) fn finish_pump(&mut self) {
        if self.finished {
            self.emit(SimEvent::Finish { time_fs: self.time });
        }
        if (self.finished || self.stopped) && !self.finish_notified {
            self.finish_notified = true;
            for o in &mut self.observers {
                o.on_finish();
            }
        }
    }
}
