//! The lockstep parallel driver (`sim/par.rs`): K partition simulators run
//! on scoped threads, synchronized by a spin barrier after every delta
//! round. Partition 0 runs on the *main* thread interleaved with the driver
//! decision, so the thread count equals the partition count (no
//! oversubscription on an N-core box with `--jobs N`) and the real observers
//! — which are not `Send` — stay on the main thread.
//!
//! `Simulator` is not `Send` (Rc arenas, raw-pointer memo keys), so the
//! partition simulators are built, run, and dropped inside their threads;
//! they report terminal state and final values through a slot, and the
//! driver builds the returned primary simulator in the main thread.
//!
//! Round protocol per timestamp: each partition steps its pump until the
//! timestamp quiesces locally (`Step::Settled`/`Empty`/`Done`), posts its
//! boundary writes and buffered events, and waits; the driver merges
//! boundary values to their reading partitions and forwards events to the
//! real observers in partition order (TimeAdvance only from the primary,
//! Finish/Stop once). If every partition settled and nothing crossed a
//! boundary, all partitions advance to the same next event time; otherwise
//! the delivered boundary values trigger another round. Any `Done` halts
//! everyone; global quiescence (no future events anywhere) emits the single
//! Stop event.

use super::partition::Plan;
use super::spinbar::SpinBarrier;
use crate::events::{Observer, SimEvent};
use crate::sim::pump::Step;
use crate::sim::Simulator;
use hdl_ir::elab::Flat;
use hdl_ir::value::Value;
use hdl_ir::SigId;
use hdl_syntax::expect_invariant;
use std::sync::Mutex;

/// Lock a mutex, recovering from poisoning (a panicked holder still leaves
/// the data usable).
fn mlock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One delivered boundary write: the signal, the optional element range
/// (`Some((msb, lsb))` for split signals), and the value.
type BoundaryVal = (SigId, Option<(u32, u32)>, Value);

/// One published boundary write as it crosses the wire: the delivery value
/// plus the NBA flag and the writer's delta epoch.
pub(in crate::sim) type BoundaryPub = (SigId, Option<(u32, u32)>, Value, bool, u64);

/// A boundary write awaiting its delivery round: the delivery value plus
/// the round it is scheduled for.
type BoundaryPending = (SigId, Option<(u32, u32)>, Value, u64);

/// The shared per-round channels: spin barrier plus each partition's
/// outbox/inbox slots.
struct Io<'a> {
    bar: &'a SpinBarrier,
    outbox: &'a [Mutex<Option<Msg>>],
    inbox: &'a [Mutex<Option<InMsg>>],
}

/// What the driver tells a partition after a round (its inbox).
#[derive(Clone)]
enum InMsg {
    /// Apply these boundary values, then run another round. The optional
    /// range splices element-granular updates into split (per-element
    /// owned) signals.
    Deliver(Vec<BoundaryVal>),
    /// The timestamp quiesced globally: advance to this time.
    Advance(u64),
    /// A partition is done: stop.
    Halt,
}

/// What a partition posts after a round (its outbox).
struct Msg {
    step: Step,
    time: u64,
    /// `(sig, range, value, nba, epoch)` — `range` is `Some((msb, lsb))`
    /// for element-granular publishes of split signals. NBA writes are
    /// delivered later rounds, ordered by the writer's delta epoch within
    /// the publishing round.
    boundary: Vec<BoundaryPub>,
    events: Vec<SimEvent>,
}

/// What a partition thread reports back at the end (its result slot).
pub(super) struct PartResult {
    pub(super) time: u64,
    pub(super) vals: Vec<Value>,
    pub(super) prev: Vec<Value>,
    pub(super) mems: Vec<Vec<Value>>,
    pub(super) finished: bool,
    /// `std.env.finish(status)` latched by this partition's systask (the
    /// calling partition is rarely the primary).
    pub(super) finish_status: Option<i32>,
    pub(super) stopped: bool,
    pub(super) error_stopped: bool,
    pub(super) interrupt_info: Option<(String, i32)>,
    pub(super) first_failure_span: Option<hdl_syntax::source::Span>,
    pub(super) first_failure_scope: Option<String>,
    /// The stopping partition's first-cause ledger entry; merged into the
    /// primary so the summary names the real cause of a parallel stop.
    pub(super) stop_reason: Option<super::super::stop::StopReason>,
}

/// Per-partition observer that buffers events for the driver to merge.
struct BufObs {
    buf: std::rc::Rc<std::cell::RefCell<Vec<SimEvent>>>,
    wants_stmt: bool,
    wants_sig: bool,
}

impl Observer for BufObs {
    fn on_event(&mut self, ev: &SimEvent) {
        self.buf.borrow_mut().push(ev.clone());
    }
    fn wants_stmt_exec(&self) -> bool {
        self.wants_stmt
    }
    fn wants_signal_changes(&self) -> bool {
        self.wants_sig
    }
}

/// Driver decision after one round.
enum Decision {
    /// Deliver boundary values to each partition, then run another round.
    Deliver,
    /// Advance every partition to this time.
    Advance(u64),
    /// A partition is done — halt everyone.
    Halt,
    /// Global quiescence: emit the one Stop event and halt.
    GlobalStop,
}

/// Run the lockstep loop and return the primary simulator (built in the main
/// thread with the merged terminal state and final values); the real
/// observers saw every event already.
pub(super) fn run(
    flat: &Flat,
    plan: Plan,
    max_time_fs: u64,
    mut observers: Vec<Box<dyn Observer>>,
    setup: &(dyn Fn(&mut Simulator, usize) + Sync),
) -> Simulator {
    let shared = Shared::new(plan.parts.len());
    let ctx = Ctx {
        flat,
        setup,
        wants_stmt: observers.iter().any(|o| o.wants_stmt_exec()),
        wants_sig: observers.iter().any(|o| o.wants_signal_changes()),
        max_time_fs,
    };
    let mut state = DriverState::default();
    std::thread::scope(|scope| {
        for (p, part) in plan.parts.iter().enumerate().skip(1) {
            let cfg = part.clone();
            let shared = &shared;
            let ctx = &ctx;
            scope.spawn(move || worker_main(ctx, p, cfg, shared));
        }
        // Partition 0 on the main thread, interleaved with the driver.
        run_primary(&ctx, &plan, &shared, &mut observers, &mut state);
    });
    super::primary::build_primary(flat, &plan, shared.results, observers, state)
}

/// Channels shared by all partition threads and the driver: the spin
/// barrier, each partition's outbox/inbox, and the result slots.
struct Shared {
    bar: SpinBarrier,
    outbox: Vec<Mutex<Option<Msg>>>,
    inbox: Vec<Mutex<Option<InMsg>>>,
    results: Vec<Mutex<Option<PartResult>>>,
}

impl Shared {
    fn new(k: usize) -> Self {
        Shared {
            bar: SpinBarrier::new(k),
            outbox: (0..k).map(|_| Mutex::new(None)).collect(),
            inbox: (0..k).map(|_| Mutex::new(None)).collect(),
            results: (0..k).map(|_| Mutex::new(None)).collect(),
        }
    }

    fn io(&self) -> Io<'_> {
        Io {
            bar: &self.bar,
            outbox: &self.outbox,
            inbox: &self.inbox,
        }
    }
}

/// Immutable per-run context handed to every partition thread.
struct Ctx<'a> {
    flat: &'a Flat,
    setup: &'a (dyn Fn(&mut Simulator, usize) + Sync),
    wants_stmt: bool,
    wants_sig: bool,
    max_time_fs: u64,
}

/// One worker thread: build its partition simulator, run the lockstep loop,
/// report the result.
fn worker_main(ctx: &Ctx, p: usize, cfg: super::PartCfg, shared: &Shared) {
    let (mut sim, buf) = build_part(
        ctx.flat,
        cfg,
        ctx.setup,
        p,
        ctx.wants_stmt,
        ctx.wants_sig,
        ctx.max_time_fs,
    );
    part_loop(p, &mut sim, &buf, ctx.max_time_fs, &shared.io());
    mlock(&shared.results[p]).replace(take_result(&mut sim));
}

/// Partition 0 runs on the main thread, interleaved with the driver decision.
fn run_primary(
    ctx: &Ctx,
    plan: &Plan,
    shared: &Shared,
    observers: &mut [Box<dyn Observer>],
    state: &mut DriverState,
) {
    let (mut sim, buf) = build_part(
        ctx.flat,
        plan.parts[0].clone(),
        ctx.setup,
        0,
        ctx.wants_stmt,
        ctx.wants_sig,
        ctx.max_time_fs,
    );
    primary_loop(
        plan,
        &mut sim,
        &buf,
        ctx.max_time_fs,
        &shared.io(),
        observers,
        state,
    );
    mlock(&shared.results[0]).replace(take_result(&mut sim));
}

/// Build and configure one partition simulator with its buffering observer.
fn build_part(
    flat: &Flat,
    cfg: super::PartCfg,
    setup: &(dyn Fn(&mut Simulator, usize) + Sync),
    p: usize,
    wants_stmt: bool,
    wants_sig: bool,
    max_time_fs: u64,
) -> (Simulator, std::rc::Rc<std::cell::RefCell<Vec<SimEvent>>>) {
    let mut sim = Simulator::new(flat.clone());
    setup(&mut sim, p);
    sim.set_partition(cfg);
    let buf = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    sim.add_observer(Box::new(BufObs {
        buf: buf.clone(),
        wants_stmt,
        wants_sig,
    }));
    sim.progress_arm(max_time_fs, false);
    sim.ensure_started();
    (sim, buf)
}

/// Collect a finished partition's result slot.
fn take_result(sim: &mut Simulator) -> PartResult {
    PartResult {
        time: sim.time(),
        vals: std::mem::take(&mut sim.vals),
        prev: std::mem::take(&mut sim.prev),
        mems: std::mem::take(&mut sim.mems),
        finished: sim.finished,
        finish_status: sim.finish_status,
        stopped: sim.stopped,
        error_stopped: sim.error_stopped,
        interrupt_info: sim.interrupt_info.clone(),
        first_failure_span: sim.first_failure_span,
        first_failure_scope: sim.first_failure_scope.clone(),
        stop_reason: sim.stop_cause.clone(),
    }
}

/// One worker partition thread's loop: step to local quiescence, post,
/// exchange. Partition 0's equivalent runs interleaved with the driver in
/// `primary_loop`.
fn part_loop(
    p: usize,
    sim: &mut Simulator,
    buf: &std::rc::Rc<std::cell::RefCell<Vec<SimEvent>>>,
    max_time_fs: u64,
    io: &Io,
) {
    let mut delta_count = 0u64;
    loop {
        let step = step_to_quiescence(sim, max_time_fs, &mut delta_count);
        *mlock(&io.outbox[p]) = Some(Msg {
            step,
            time: sim.time(),
            boundary: sim.take_boundary_out(),
            events: std::mem::take(&mut *buf.borrow_mut()),
        });
        io.bar.wait(); // B1: driver reads outboxes
        io.bar.wait(); // B2: driver wrote inboxes
        if !apply_inbox(sim, mlock(&io.inbox[p]).take(), &mut delta_count) {
            break;
        }
    }
}

/// The main thread's loop: partition 0 steps to quiescence, posts, then the
/// driver decision runs on this thread (forwarding events to the real
/// observers), then all partitions consume their inbox.
fn primary_loop(
    plan: &Plan,
    sim: &mut Simulator,
    buf: &std::rc::Rc<std::cell::RefCell<Vec<SimEvent>>>,
    max_time_fs: u64,
    io: &Io,
    observers: &mut [Box<dyn Observer>],
    state: &mut DriverState,
) {
    let k = plan.parts.len();
    let mut delta_count = 0u64;
    loop {
        let step = step_to_quiescence(sim, max_time_fs, &mut delta_count);
        *mlock(&io.outbox[0]) = Some(Msg {
            step,
            time: sim.time(),
            boundary: sim.take_boundary_out(),
            events: std::mem::take(&mut *buf.borrow_mut()),
        });
        io.bar.wait(); // B1: everyone posted
        let msgs: Vec<Msg> = (0..k)
            .map(|p| expect_invariant!(mlock(&io.outbox[p]).take(), "outbox posted"))
            .collect();
        let decision = decide(plan, &msgs, observers, io.inbox, state);
        io.bar.wait(); // B2: inboxes written
        let mine = mlock(&io.inbox[0]).take();
        if !apply_inbox(sim, mine, &mut delta_count) {
            break;
        }
        if matches!(decision, Decision::Halt | Decision::GlobalStop) {
            break;
        }
    }
}

/// Step one partition until its timestamp quiesces (`Settled`/`Empty`) or
/// it is done. Returns the step and the event buffer (kept alive here so
/// the `Msg` can drain it).
fn step_to_quiescence(sim: &mut Simulator, max_time_fs: u64, delta_count: &mut u64) -> Step {
    // Soft stepping: a locally empty event queue is `Empty`, not `Done` —
    // a boundary delivery from another partition can still wake this
    // partition's processes at the same timestamp.
    let step = loop {
        match sim.pump_step(max_time_fs, true, delta_count) {
            Step::Again => continue,
            s => break s,
        }
    };
    if step == Step::Done {
        // Emit the terminal Finish event into the round's buffer (the
        // serial pump does this in `finish_pump`).
        sim.finish_pump();
    }
    step
}

/// Apply one inbox message; returns false when the partition must stop.
fn apply_inbox(sim: &mut Simulator, msg: Option<InMsg>, delta_count: &mut u64) -> bool {
    match msg {
        Some(InMsg::Deliver(items)) => {
            for (s, range, v) in items {
                sim.apply_boundary(s, range, v);
            }
            true
        }
        Some(InMsg::Advance(t)) => {
            if let Some(dc) = sim.advance_time(t, *delta_count) {
                *delta_count = dc;
            }
            true
        }
        Some(InMsg::Halt) | None => false,
    }
}

/// Mutable driver bookkeeping shared across rounds.
#[derive(Default)]
pub(super) struct DriverState {
    finish_seen: bool,
    stop_seen: bool,
    failures: u64,
    first_failure_span: Option<hdl_syntax::source::Span>,
    first_failure_scope: Option<String>,
    global_stop: bool,
    /// Boundary writes awaiting their delivery round: `(sig, range, value,
    /// round)`.
    pending: Vec<BoundaryPending>,
    /// Current lockstep round number.
    round: u64,
}

impl DriverState {
    /// `(failures, first_failure_span, first_failure_scope, global_stop)`
    /// merged into the primary.
    pub(super) fn merge_summary(
        &self,
    ) -> (u64, Option<hdl_syntax::source::Span>, Option<String>, bool) {
        (
            self.failures,
            self.first_failure_span,
            self.first_failure_scope.clone(),
            self.global_stop,
        )
    }
}

/// The driver's per-round decision: merge events to the real observers,
/// route boundary values, and choose the next inbox message for everyone.
fn decide(
    plan: &Plan,
    msgs: &[Msg],
    observers: &mut [Box<dyn Observer>],
    inbox: &[Mutex<Option<InMsg>>],
    state: &mut DriverState,
) -> Decision {
    state.round += 1;
    forward_events(msgs, observers, state);
    let deliveries = route_boundary(plan, msgs, state);
    let any_boundary = deliveries.iter().any(|d| !d.is_empty()) || !state.pending.is_empty();
    let decision = classify(msgs, any_boundary);
    write_inboxes(&decision, msgs, deliveries, inbox, observers, state);
    decision
}

/// Route boundary writes to their reading partitions. Immediate writes
/// published in round `r` are delivered in round `r`'s inbox (applied at the
/// start of round `r+1`); NBA writes are scheduled for later rounds ordered
/// by the writer's delta epoch within its publishing round, so a
/// cross-partition reader woken by an earlier write still sees the pre-NBA
/// value — matching serial delta semantics (`q <= q+1` must not be visible
/// to a process woken by the same clock edge).
fn route_boundary(plan: &Plan, msgs: &[Msg], state: &mut DriverState) -> Vec<Vec<BoundaryVal>> {
    let mut deliveries: Vec<Vec<BoundaryVal>> = vec![Vec::new(); plan.parts.len()];
    let route =
        |s: SigId, range: Option<(u32, u32)>, v: &Value, deliveries: &mut Vec<Vec<BoundaryVal>>| {
            for &r in &plan.readers[s as usize] {
                deliveries[r].push((s, range, v.clone()));
            }
        };
    // Deliver everything whose scheduled round has arrived, in publish
    // order (a signal written several times in one round must reach its
    // readers last-write-wins, exactly like serial delta order).
    let r = state.round;
    let mut future = Vec::new();
    for (s, range, v, dr) in std::mem::take(&mut state.pending) {
        if dr <= r {
            route(s, range, &v, &mut deliveries);
        } else {
            future.push((s, range, v, dr));
        }
    }
    state.pending = future;
    // Schedule this round's writes.
    for m in msgs {
        let e_first = m.boundary.iter().map(|b| b.4).min();
        for (s, range, v, nba, e) in &m.boundary {
            let dr = if *nba {
                r + 1 + e.saturating_sub(e_first.unwrap_or(*e))
            } else {
                r + 1
            };
            state.pending.push((*s, *range, v.clone(), dr));
        }
    }
    deliveries
}

/// Classify the round: halt on any Done, advance on global quiescence,
/// otherwise deliver boundary values for another round.
fn classify(msgs: &[Msg], any_boundary: bool) -> Decision {
    let all_settled = msgs
        .iter()
        .all(|m| matches!(m.step, Step::Settled(_) | Step::Empty));
    if msgs.iter().any(|m| m.step == Step::Done) {
        return Decision::Halt;
    }
    if all_settled && !any_boundary {
        // Lockstep: every partition is at the same timestamp, so the
        // global next event is the minimum of the local nexts.
        match msgs
            .iter()
            .filter_map(|m| match m.step {
                Step::Settled(t) => Some(t),
                _ => None,
            })
            .min()
        {
            Some(t) => Decision::Advance(t),
            None => Decision::GlobalStop,
        }
    } else {
        Decision::Deliver
    }
}

/// Write every partition's inbox for the chosen decision.
fn write_inboxes(
    decision: &Decision,
    msgs: &[Msg],
    mut deliveries: Vec<Vec<BoundaryVal>>,
    inbox: &[Mutex<Option<InMsg>>],
    observers: &mut [Box<dyn Observer>],
    state: &mut DriverState,
) {
    match decision {
        Decision::Advance(t) => {
            for slot in inbox.iter() {
                *mlock(slot) = Some(InMsg::Advance(*t));
            }
        }
        Decision::Deliver => {
            for (slot, d) in inbox.iter().zip(deliveries.iter_mut()) {
                *mlock(slot) = Some(InMsg::Deliver(std::mem::take(d)));
            }
        }
        Decision::Halt => halt_all(inbox),
        Decision::GlobalStop => {
            // No partition has a future event, so nothing can wake anyone
            // — emit the one Stop event (serial emits it in `pump_step`).
            let t = msgs[0].time;
            for o in observers.iter_mut() {
                o.on_event(&SimEvent::Stop { time_fs: t });
            }
            state.stop_seen = true;
            state.global_stop = true;
            halt_all(inbox);
        }
    }
}

fn halt_all(inbox: &[Mutex<Option<InMsg>>]) {
    for slot in inbox.iter() {
        *mlock(slot) = Some(InMsg::Halt);
    }
}

/// Forward one round's events to the real observers, merged in partition
/// order; TimeAdvance only from the primary, Finish/Stop at most once.
fn forward_events(msgs: &[Msg], observers: &mut [Box<dyn Observer>], state: &mut DriverState) {
    for (p, m) in msgs.iter().enumerate() {
        for ev in &m.events {
            let keep = match ev {
                SimEvent::TimeAdvance { .. } => p == 0,
                SimEvent::Finish { .. } => !state.finish_seen,
                SimEvent::Stop { .. } => !state.stop_seen,
                _ => true,
            };
            if !keep {
                continue;
            }
            match ev {
                SimEvent::Finish { .. } => state.finish_seen = true,
                SimEvent::Stop { .. } => state.stop_seen = true,
                SimEvent::TestFailed { span, scope, .. } => {
                    state.failures += 1;
                    if state.first_failure_span.is_none() {
                        state.first_failure_span = *span;
                    }
                    if state.first_failure_scope.is_none() {
                        state.first_failure_scope = scope.clone();
                    }
                }
                _ => {}
            }
            for o in observers.iter_mut() {
                o.on_event(ev);
            }
        }
    }
}
