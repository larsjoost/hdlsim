//! The simulation kernel: event-driven, delta-cycle based.
//!
//! Semantics (Verilog side first; VHDL lowers onto the same structures):
//! - Processes scheduled in an active queue; non-blocking assigns collect into
//!   an NBA list applied after the active queue drains (next delta).
//! - Continuous assigns re-evaluate to a fixpoint each delta.
//! - When nothing is active, time advances to the next scheduled event.
//! - `#delay` suspends a process via an explicit frame stack (owned clones-free:
//!   statements are moved out of frames with `mem::replace`), resumed by a time event.
//!
//! Invariants: no allocation in the steady-state event loop beyond queue
//! pushes; deterministic (fixed RNG seed, FIFO active queue, BTreeMap time
//! queue); never panics on design content — runtime errors are Message events.

use crate::events::{Observer, SimEvent};
use hdl_ir::elab::{Flat, FlatSigId};

use std::rc::Rc;

use hdl_syntax::source::Span;

mod assign;
mod assign_mem;
mod build;
mod bytecode;
mod ckpt;
mod control;
mod depend;
mod eval;
mod eval_call;
mod eval_minmax;
mod fixpoint;
mod fmtargs;
mod fn_syscall;
mod force;
mod func_match;
mod funcs;
mod guards;
mod image;
mod introspect;
mod local_slot;
mod memfile;
mod nba_merge;
mod observe;
pub mod par;
mod resolve_net;

use par::driver::BoundaryPub;
mod probe;
mod proc_copyback;
mod proc_exec;
mod proc_watch;
mod progress;
pub use self::progress::set_progress_interval;
mod pump;
mod real_eval;
mod rng;
mod runners;
pub mod stop;
pub use self::stop::StopReason;
mod sens;
mod signal;
mod span_index;
mod stmt_arena;
mod stmt_exec;
mod systask;
mod textio;
mod type_flags;
mod value_util;

use hdl_ir::value::{Value, V0, V1};
use value_util::*;

use hdl_ir::{BinOp, Edge, Expr, SigId, Stmt};
use std::collections::{BTreeMap, HashMap, VecDeque};

/// Scheduled future event.
#[derive(Clone, Debug)]
enum Ev {
    /// Resume a suspended process at a time.
    Resume(u32),
    /// `wait until ... for T` timeout: pop the process's `WaitUntilCheck` frame and resume it — but only if the frame's wake token matches (`gen`); stale timeouts after an identical earlier wait are ignored.
    WaitTimeout(u32, u64),
    /// A delayed signal transaction (`s <= v after t;`) landing at a time.
    Nba(FlatSigId, Value, Option<u32>),
    /// Delayed part-write (indexed/sliced target) landing at a time.
    NbaExpr(Expr, Value, Option<u32>),
}

/// One interned statement list of the statement arena (`sim/stmt_arena.rs`): the statements plus, per statement, the arena ids of its child lists (branch bodies, loop parts). Built once from `flat`; immutable after, so frames can hold `Rc` handles and execute statements by reference.
#[derive(Clone, Debug)]
pub(super) struct StmtList {
    stmts: Rc<[Stmt]>,
    meta: Rc<[StmtMeta]>,
}

/// Per-statement child-list ids for one arena slot (see [`StmtList`]). `Spanned` wrappers are flattened: the inner statement shares the slot, so its meta is the inner statement's.
#[derive(Clone, Debug)]
pub(super) enum StmtMeta {
    /// Childless statement (assignments, syscalls, `wait until`, control).
    None,
    /// `Block` — its statement list.
    Block { list: u32 },
    /// `If` — taken/else branch bodies, each interned as a 1-element list
    /// (preserving the `Spanned` wrapper the executor emits events from).
    If { then: u32, els: Option<u32> },
    /// `Case` — one list per alternative body, plus the default.
    Case {
        items: Vec<u32>,
        default: Option<u32>,
    },
    /// `For` — init / step / body lists.
    For { init: u32, step: u32, body: u32 },
    /// `Repeat` — body list.
    Repeat { body: u32 },
    /// `Delay` — the statement to run after the delay.
    Delay { body: u32 },
    /// `Wait` — the statement to run after the wake.
    Wait { body: u32 },
}

/// One frame of a running process's explicit continuation stack: a statement-arena list id + program counter, or a loop/wait marker. Frames own no statement trees — entering a block, branch, or loop iteration is an integer push (the arena owns the statements; see `sim/stmt_arena.rs`).
#[derive(Clone, Debug)]
enum Frame {
    /// A statement list + program counter.
    Block { list: u32, pc: u32 },
    /// For-loop marker, sitting *below* the body/step block frames. When the
    /// frame above it finishes, the kernel runs `step` and re-tests `cond`.
    /// `after_body` distinguishes "body just finished, run step" from
    /// "step just finished, re-test cond".
    ForIter {
        cond: Expr,
        step: u32,
        body: u32,
        after_body: bool,
    },
    /// Repeat-loop marker (`repeat (n) body`): `remaining` is the count
    /// evaluated once at loop entry. Same protocol as `ForIter`.
    RepeatIter {
        remaining: i64,
        body: u32,
        after_body: bool,
    },
    /// `wait until` check, on top of the frames while the process is parked.
    /// On an edge wake the kernel re-evaluates `cond` (and re-parks on false);
    /// on a timeout wake the kernel pops the frame directly. `gen` is a wake
    /// token: each park increments a counter, and a timeout event only pops
    /// the frame whose `gen` matches — stale timeouts from an earlier wait
    /// (same pid, same deadline) are ignored.
    WaitUntilCheck {
        cond: Option<Expr>,
        edges: Vec<Edge>,
        deadline: u64,
        gen: u64,
    },
    /// Procedure call in progress on the process frame stack. The body
    /// executes as a Block frame pushed on top of this marker. When the body
    /// block finishes, this frame is popped and copy-back runs. The
    /// procedure's locals live in `ProcRt::locals_stack` (pushed alongside
    /// this frame), not here.
    ProcCall {
        fi: usize,
        modes: Vec<hdl_ir::ArgMode>,
        args: Vec<Expr>,
    },
}

impl Frame {
    fn block(list: u32) -> Frame {
        Frame::Block { list, pc: 0 }
    }
}

#[derive(Default)]
struct ProcRt {
    frames: Vec<Frame>,
    /// Stack of active procedure-call locals, parallel to ProcCall frames
    /// in `frames`. The top entry is the innermost procedure's locals; the
    /// exec loop passes it to `eval_expr` so procedure-local variable reads
    /// resolve. Pushed when a ProcCall frame is pushed, popped when it's
    /// popped.
    locals_stack: Vec<Vec<Value>>,
}

enum Control {
    Done,
    Suspend(u64),
    /// Park the process until one of the listed signal edges occurs.
    Wait,
    /// `break;`/`exit`: pop through the Nth enclosing loop marker
    /// (1 = innermost; `EXIT lbl` counts from the exit site).
    Break(u32),
    /// `continue;`/`next`: pop the N-1 markers above the Nth loop.
    Continue(u32),
}

/// The simulation kernel state. A flat record of the scheduler, signal
/// storage, and runtime configuration: most fields are their own
/// documentation. `Default` gives the empty-design state (every table
/// empty, counters zero); [`Simulator::new`] (see `sim/build.rs`) layers
/// the elaborated design and the non-default budgets on top.
#[derive(Default)]
pub struct Simulator {
    flat: Flat,
    vals: Vec<Value>,
    prev: Vec<Value>,
    /// Per-signal value history (time, value) for 'delayed(T) — only
    /// populated when a 'delayed attribute is used somewhere.
    sig_history: Vec<Vec<(u64, Value)>>,
    /// Per-signal stamp of the pump iteration ("delta epoch") in which the
    /// signal last changed, and the never-reset epoch counter. Edge tests are
    /// true only while the change is current (stamp of `epoch` or `epoch-1`).
    delta_epoch: u64,
    sig_evt: Vec<u64>,
    /// Verilog `force`: while `Some` the value is held; `release` clears it.
    forced: Vec<Option<Value>>,
    /// Per-signal precomputed "name's last segment starts with `__`" flag —
    /// lowering-internal mirrors never wake processes (see
    /// `schedule_sensitive`); the check runs on every signal change.
    sig_internal: Vec<bool>,
    mems: Vec<Vec<Value>>, // per memory signal: mems[sig] if is_mem
    is_mem: Vec<bool>,
    active: VecDeque<u32>,
    /// Pending same-delta NBA transactions in scheduling order (see `sim/nba_merge.rs`).
    nba: Vec<nba_merge::NbaTxn>,
    time_events: BTreeMap<u64, Vec<Ev>>,
    /// Recycled per-timestamp event lists: `advance_time` returns the
    /// consumed Vec here and `push_time_event` reuses it, so a clocked run
    /// does not malloc/free one small Vec per timestamp (measured ~13% of a
    /// 5M-cycle counter run in malloc/free alone).
    ev_pool: Vec<Vec<Ev>>,
    /// Reused wavefront buffer for the assign fixpoint (same idea: one
    /// small Vec per sweep would otherwise be allocated per delta).
    wave_scratch: Vec<usize>,
    time: u64,
    proc_sens: Vec<Vec<Edge>>,
    proc_all: Vec<Vec<FlatSigId>>,
    proc_rt: Vec<ProcRt>,
    /// Active procedural continuous assignments (LRM 9.2.2): registered by
    /// `assign lhs = rhs;` in a process, removed by `deassign lhs;`. Swept
    /// with the continuous assigns in every fixpoint.
    proc_assigns: Vec<(FlatSigId, Expr, Expr)>,
    /// Parallel to `proc_assigns`: each PCA's classified dependence set
    /// (`None` = eager). See `sim/depend.rs`.
    proc_assign_deps: Vec<Option<Vec<SigId>>>,
    /// Partition configuration when running under the lockstep parallel
    /// driver (`sim/par.rs`): which procs/assigns this instance owns and
    /// which owned signals are boundary (read by other partitions). `None`
    /// = serial mode, the default.
    part: Option<Box<par::PartCfg>>,
    /// Boundary-signal writes made since the last lockstep exchange
    /// (collected in `set_sig`, drained by the parallel driver): value,
    /// optional split range, NBA flag, and the writer's `delta_epoch` —
    /// NBA writes reach readers one or more rounds later, matching serial
    /// delta semantics. See `par::BoundaryPub`.
    boundary_out: Vec<BoundaryPub>,
    /// True while applying the NBA region (tags boundary publishes).
    in_nba: std::cell::Cell<bool>,
    /// Number of partitions the last parallel run used (0 = serial).
    par_parts: usize,
    /// Function/procedure registry: name → indices into `flat.functions`.
    /// Overloads share a bare name, so lookups with several candidates
    /// resolve by formal count (`func_match`).
    funcs: HashMap<String, Vec<usize>>,
    math_stub_cache: std::cell::RefCell<HashMap<String, Option<usize>>>,
    observers: Vec<Box<dyn Observer>>,
    /// Whether any observer consumes [`SimEvent::StmtExec`] (see
    /// `Observer::wants_stmt_exec`); recomputed in `add_observer` and
    /// `false` with no observers, gating the per-statement emit.
    stmt_exec_watchers: bool,
    /// Whether any observer consumes [`SimEvent::SignalChange`]/`Driver`
    /// (see `Observer::wants_signal_changes`); gates the per-change emit.
    signal_change_watchers: bool,
    finished: bool,
    stopped: bool,
    started: bool,
    finish_notified: bool,
    /// STATUS argument of VHDL `std.env.finish(status)` (VHDL-2008). Verilog
    /// `$finish(n)` does not set this — its argument is a diagnostic level.
    finish_status: Option<i32>,
    /// Number of test failures seen (severity error/failure, `$error`/`$fatal`).
    failures: u64,
    /// `--no-abort-on-failure`: record severity failures without stopping (census mode).
    no_abort_on_failure: bool,
    /// Wake-token counter for `wait until` parks (see `Frame::WaitUntilCheck`).
    wait_gen: u64,
    /// `--trace` — stderr execution trace of wait/wake scheduling.
    trace_on: bool,
    /// Finer trace flags (`--trace-dispatch`, `--trace-picked`,
    /// `--trace-calls`), each read on its rare diagnostic path only.
    trace_dispatch: bool,
    trace_picked: bool,
    trace_calls: bool,
    /// `--trace-frames` — dump the process frame stack on each exec_frames step.
    trace_frames: bool,
    monitor: Vec<Vec<Expr>>,
    monitor_last: Vec<Option<Vec<Value>>>,
    delta_guard: u32,
    /// Interpreter steps in the current process activation — runaway-loop
    /// budget (see `exec_frames`). Override: `--max-proc-steps`.
    proc_steps: u64,
    max_proc_steps: u64,
    /// Nesting depth of user function/procedure calls — runaway-recursion
    /// guard (see `run_func`). Override: `--max-func-depth`.
    fn_depth: std::cell::Cell<usize>,
    max_func_depth: usize,
    /// Latched when `fn_depth` passes the budget: the name of the function
    /// at detection. The pump reports it and stops the simulation.
    fn_recursion: std::cell::RefCell<Option<String>>,
    /// Report/assert statements fired while executing a subprogram body
    /// (latched by `FnRunner` — `&Simulator` cannot emit): `(text,
    /// severity, span-at-fire)` in fire order. The pump drains it
    /// (`report_fn_reports`) and records a test failure for
    /// error/failure, with the fire-time span locating the statement.
    fn_reports: std::cell::RefCell<
        Vec<(
            String,
            crate::events::MessageSeverity,
            Option<hdl_syntax::source::Span>,
        )>,
    >,
    /// Latched by `slot_splice` when dropping a write whose offset would
    /// grow the slot into a multi-gigabit allocation; the pump reports it
    /// (`&Simulator` cannot emit from inside one evaluation).
    slot_spill: std::cell::RefCell<Option<String>>,
    /// Function/procedure calls in the current process activation — runaway
    /// guard for loops whose body only calls functions (the per-activation
    /// interpreter-step budget in `exec_frames` cannot see inside one
    /// statement). Override: `--max-fn-calls`.
    fn_calls: std::cell::Cell<u64>,
    max_fn_calls: u64,
    /// Latched when `fn_calls` passes the budget: (process origin, function
    /// name). The pump reports it and stops the simulation.
    fn_runaway: std::cell::RefCell<Option<(String, String)>>,
    /// Fast-path flag mirroring `fn_runaway.is_some()`: once latched, every
    /// function call unwinds with X instead of grinding on.
    fn_runaway_hit: std::cell::Cell<bool>,
    /// Latched on integer div/mod/rem by zero (LRM 7.2.1 hard error).
    math_fault: std::cell::Cell<bool>,
    /// Function index at call-tree depth 1 (the root of the current call
    /// tree) — reported with the runaway latch to identify the entry point.
    cur_root_fn: std::cell::Cell<Option<usize>>,
    /// Active function call chain (indices, innermost last) — captured when
    /// the runaway latch fires so the report can show the recursion cycle.
    fn_stack: std::cell::RefCell<Vec<usize>>,
    /// Names of the call chain captured at latch time (`fn_stack` clone).
    fn_chain: std::cell::RefCell<Vec<String>>,
    /// Loop guards tripped (`exec_for`'s 1M-iteration ceiling): function
    /// name → trip count. Reported as warnings by the pump — the loop's
    /// result is truncated, which the design must see.
    loop_guard_hits: std::cell::RefCell<std::collections::HashMap<String, u64>>,
    /// Calls executed into a bodiless (interface-only) subprogram stub:
    /// function name → call count. The empty body silently returns the
    /// default value of the return type; the pump drains the latch as a
    /// warning so the design sees it.
    no_body_calls: std::cell::RefCell<std::collections::HashMap<String, u64>>,
    /// Graceful memory guard (`--max-mem-mb` in MiB): exceeding it
    /// stops the run with an actionable diagnostic instead of an OOM kill.
    max_mem_kb: Option<u64>,
    /// Throttle counter for the guard's `/proc` reads.
    mem_checks: std::cell::Cell<u64>,
    /// Stopped by an internal error guard (combinational loop, delta/step
    /// limit): the run must fail the process exit code, not exit 0.
    error_stopped: bool,
    /// The first cause that ended the run (`sim/stop.rs`); the CLI's
    /// summary reports it. First site to note wins.
    stop_cause: Option<stop::StopReason>,
    /// Process currently executing (for driver tracing); `None` outside
    /// processes, `Some(u32::MAX)` while re-evaluating continuous assigns.
    cur_proc: Option<u32>,
    /// Source span of the statement currently executing — latched by the
    /// `Stmt::Spanned` arm of `exec_stmt` and attached to Message/TestFailed
    /// events, so a transcript line can point at the responsible source.
    cur_span: Option<Span>,
    /// Span of the first failing statement (latched by `fail`) — reported in
    /// the CLI's FAILED summary so the failure has a jump-to location even if
    /// the transcript line was missed.
    first_failure_span: Option<Span>,
    /// Per-signal last driver: (proc, time_fs). proc == u32::MAX = assign.
    last_driver: Vec<Option<(u32, u64)>>,
    /// "Parked at a wait" per process — O(1) park check and wake. The wait's
    /// wake edges live in `sens_index` while parked (see `park`).
    parked: Vec<bool>,
    /// Inverse of the processes' CURRENT sensitivity: signal → (proc id,
    /// arm generation) pairs woken by a change on it. Generation 0 entries
    /// are the declared sensitivity; `park` pushes fresh generations so stale
    /// entries are reclaimed by compaction (without the stamp, re-parking on
    /// the same signal every `@(posedge clk)` would grow the list O(n²)).
    sens_index: Vec<Vec<(u32, u64)>>,
    /// Per-process arm generation: which `sens_index` entries are live for
    /// it (0 = the declared list, restored by `unpark`/`park_declared`).
    arm_gen: Vec<u64>,
    /// Source of fresh park generations (see `sens_index`).
    park_seq: u64,
    /// Each process's live wake list — the declared sensitivity, or the
    /// edges of the wait it is parked on (`park` swaps them in, `unpark`
    /// restores the declared list from `proc_sens`).
    cur_sens: Vec<Vec<Edge>>,
    /// While parked on a wait: the declared list stashed by `park` and
    /// restored by `unpark`. Empty whenever the process is not parked on an
    /// explicit wait (including `park_declared` re-arms, where `cur_sens`
    /// already holds the declared list).
    saved_sens: Vec<Vec<Edge>>,
    /// Reused wake-list scratch for `schedule_sensitive` (taken while in
    /// use so nested calls from re-entrant scheduling stay correct).
    wake_scratch: Vec<u32>,
    /// "Already queued in `active`" per process — O(1) activate dedupe.
    in_active: Vec<bool>,
    /// RNG state for $random (Cell so expression evaluation can stay &self).
    rng: std::cell::Cell<u64>,
    /// Object memory signal for SV classes: class name → `__objmem_<Class>`
    /// (used for the object word width).
    objmem: HashMap<String, FlatSigId>,
    /// Live class objects: class name → one word per allocated object.
    /// RefCell so field writes work from &self (function bodies) too.
    objs: std::cell::RefCell<HashMap<String, Vec<Value>>>,
    /// std.textio read positions: file path → lines already consumed by
    /// `readline` (RefCell so `endfile` can peek from &self expression eval).
    textio_pos: std::cell::RefCell<HashMap<String, usize>>,
    /// Dynamically opened files: `$file:…` marker (or a literal-path file's
    /// path) → the actual filesystem path bound by `$textio_file_open`.
    open_files: HashMap<String, String>,
    /// Current object handle while executing a class method (`$this`).
    cur_obj: std::cell::Cell<u64>,
    /// Index of the function whose frame is currently executing (`None`
    /// outside functions) — lets dispatch detect a self-call.
    cur_fn: std::cell::Cell<Option<usize>>,
    /// External stop request (e.g. the live wave window's Stop button):
    /// checked once per event-loop iteration in `run`.
    stop_flag: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// External-interrupt flag (SIGINT/SIGTERM via the CLI): when set, the
    /// pump dumps the current location and ends the run with `interrupt_rc`.
    /// Separate from `stop_flag`, whose set just finishes quietly (live
    /// viewer Stop button).
    interrupt_flag: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Exit code for an interrupt stop (130 = shell convention for SIGINT).
    interrupt_rc: i32,
    /// Wall-clock budget for the whole run (`--max-wall`), checked in pump.
    wall_budget: Option<std::time::Duration>,
    /// First pump entry — anchors wall-budget and heartbeat measurements.
    wall_start: std::cell::Cell<Option<std::time::Instant>>,
    /// Last pump-visible time advance / heartbeat print (heartbeat only).
    last_advance: Option<std::time::Instant>,
    last_heartbeat: std::cell::Cell<Option<std::time::Instant>>,
    /// `--progress` simulation ticks: decile lines against `--max-time`, or
    /// wall-clock rate-limited lines without it (see the `progress` module).
    progress: progress::SimProgress,
    /// Set when the run ended via signal or wall budget: (reason, exit code).
    interrupt_info: Option<(String, i32)>,
    /// Most recently dispatched process — the between-events fallback for
    /// `where_am_i` (nothing is executing at the check point itself).
    last_proc: Option<u32>,
    /// Live fixpoint progress for the heartbeat/`where_am_i` during the
    /// concurrent-assign sweep (cur_proc holds the u32::MAX sentinel):
    /// sweep number, and assigns changed in the previous sweep.
    fix_sweep: u64,
    fix_changed: u64,
    /// Continuous-assign worklist (see `sim/depend.rs`): dependents per
    /// signal (ascending assign indexes) and the *eager* assign list —
    /// assigns whose RHS dependence is not statically classifiable, so
    /// they re-evaluate in every wavefront. Derived from `flat`, never
    /// checkpointed: rebuilt lazily.
    sig_dependents: Vec<Vec<usize>>,
    assign_eager: Vec<usize>,
    assign_index_built: bool,
    /// Multi-driven (resolved-subtype) signals: per-driver slots so the
    /// fixpoint resolves values per bit instead of last-write-wins.
    multi_driven: Vec<bool>,
    driver_vals: Vec<Vec<Value>>,
    driver_assigns: Vec<Vec<usize>>,
    /// Per-assign-slot "driver has written" flags (resolved-subtype
    /// signals only) and the latest procedural write (NBA/process) to a
    /// resolved signal — both feed the user resolution function.
    driver_written: Vec<Vec<bool>>,
    proc_driver: Vec<Option<Value>>,
    /// Per-function dependence summaries (purity + global reads, see
    /// `sim/depend.rs`); classifies `Expr::Call` during worklist extraction.
    func_deps: Vec<depend::FuncDep>,
    /// Signals changed since the last fixpoint entry (`set_sig` pushes):
    /// the next wavefront's seed.
    dirty_sigs: Vec<SigId>,
    /// False until a fixpoint has settled at least once (construction and
    /// checkpoint restore): the next fixpoint must then evaluate every
    /// assign, because initial/restored values bypass `set_sig` and are
    /// invisible to the dirty set.
    assigns_ever_settled: bool,
    /// Statement arena (`sim/stmt_arena.rs`): interned statement lists,
    /// built once from `flat` at construction. Frames reference lists by
    /// id; ids are deterministic (flat order, pre-order), so checkpoint
    /// frames' ids round-trip through the rebuild.
    stmt_lists: Vec<StmtList>,
    /// Root list id per process (index = pid): the process body interned
    /// as a 1-element list, pushed when an activation starts with empty
    /// frames.
    proc_roots: Vec<u32>,
    /// Function/procedure bodies as `Arc<Stmt>` (aliasing `flat.functions`):
    /// stable node addresses for memo keys; `run_procedure` borrows the body
    /// with a cheap `Arc` clone instead of deep-cloning `FlatFunc` per call.
    fn_bodies: Vec<std::sync::Arc<Stmt>>,
    /// Function/procedure body list ids in the statement arena (index = fn
    /// idx), interned at construction so a procedure body can be pushed as a
    /// frame on the process stack (wait-in-procedure support).
    fn_body_lists: Vec<u32>,
    /// Timescale precision in femtoseconds (top `` `timescale ``): `%t`
    /// prints the time scaled to this.
    pub(super) time_precision_fs: u64,
    /// Call-site overload-resolution memo (`sim/eval_call.rs`); stable trees only.
    call_target: std::cell::RefCell<std::collections::HashMap<eval_call::CallKey, Option<usize>>>,
    /// Watched signals (`--watch`): (sig id, display name); see `observe.rs`.
    watch: Vec<(u32, String)>,
    /// Watched processes (`--watch` names matching no signal) and their
    /// recorded wake reasons; see `observe.rs`.
    proc_watch: proc_watch::ProcWatch,
    /// `file:line` snapshot for kernel-side watch lines (`sim/span_index.rs`).
    span_index: Option<span_index::SpanIndex>,
    /// Watch modes: only metavarue transitions (`--watch-x`), a value
    /// snapshot per timestamp (`--watch-deltas`), and the total line
    /// cap (`--watch-max`) with the running count.
    watch_x_only: bool,
    watch_snapshots: bool,
    watch_max_lines: u64,
    watch_lines: u64,
    /// `--when` rules (`--when 'sig=value@T'`): echo a line on change,
    /// filtered by value and time window — see `probe.rs`. Empty by
    /// default (hot-path check: bare `is_empty()`).
    when_rules: Vec<probe::WhenRule>,
    /// `--examine` rules: one settled-value print per rule at its time point
    /// (or the end-of-run value), deduped via `printed`.
    examine_rules: Vec<probe::ExamineRule>,
    /// `--trace-assign` rules: log every continuous-assign evaluation
    /// driving the named signals with the values its RHS read — see
    /// `probe.rs`. Empty by default (hot-path check: bare `is_empty()`).
    trace_assigns: Vec<probe::TraceAssign>,
    /// Silence the "N rule(s) armed" lines when arming probes (parallel
    /// partitions arm silently; only partition 0 reports). Default false.
    probe_silent: bool,
    /// Delta cycle number within the current timestamp (pump's
    /// `delta_count`), shown in watch lines so the settling sequence of a
    /// single timestamp is readable.
    delta_no: u64,
    /// Interpreter statements executed by the current function activation —
    /// drives the FnRunner heartbeat/stop checks (loops inside function
    /// bodies run entirely inside FnRunner and touch no other budget).
    fn_steps: std::cell::Cell<u64>,
    /// Memoized `expr_real`/`expr_signed` classification, keyed by node
    /// address — see `sim/type_flags.rs` for the stability contract.
    expr_flags_memo: std::cell::RefCell<type_flags::FlagMemo>,
    /// Set only while evaluating trees owned by `flat` (the assign fixpoint,
    /// `run_func` bodies): the only contexts whose node addresses are stable
    /// enough to memoize type flags against. See `sim/type_flags.rs`.
    expr_memo: std::cell::Cell<bool>,
    /// True when the expression being evaluated belongs to a
    /// Simulator-lifetime-stable tree (flat/arena-owned) — the gate for the
    /// bytecode compile cache (`expr_code`); the per-call clone contexts
    /// (procedure bodies, PCA registrations, edge `iff` clones, widened RHS
    /// rewrites) set it false like `expr_memo`. See `sim/bytecode.rs`.
    stable_trees: std::cell::Cell<bool>,
    /// Compiled-expression cache: (tree root, frame-length tag) → bytecode.
    /// See `sim/bytecode.rs`.
    expr_code: std::cell::RefCell<bytecode::CodeMemo>,
    /// Reused value stack for the bytecode runner.
    code_stack: std::cell::RefCell<Vec<Value>>,
}

impl Simulator {
    pub fn add_observer(&mut self, o: Box<dyn Observer>) {
        // Per-statement events are only built when some observer consumes
        // them: they are ~one per executed statement, and observers that
        // ignore them (transcript, watchers, capture) declare that with
        // `wants_stmt_exec() == false` so the build is skipped entirely.
        self.observers.push(o);
        self.stmt_exec_watchers = self.observers.iter().any(|o| o.wants_stmt_exec());
        self.signal_change_watchers = self.observers.iter().any(|o| o.wants_signal_changes());
    }

    pub fn flat(&self) -> &Flat {
        &self.flat
    }

    pub fn time(&self) -> u64 {
        self.time
    }

    fn emit(&mut self, ev: SimEvent) {
        for o in &mut self.observers {
            o.on_event(&ev);
        }
    }

    /// Execution trace line (`--trace` on stderr): wait/wake events,
    /// signal wakes, and timeouts — for debugging scheduler semantics without
    /// a wave viewer.
    fn trace(&self, msg: impl std::fmt::Display) {
        if self.trace_on {
            eprintln!("TRACE t={}fs: {}", self.time, msg);
        }
    }

    /// `--trace-frames`: dump one process's frame stack for debugging the
    /// frame machine (wait-in-procedure, loop markers, ProcCall frames).
    fn trace_frame_stack(&self, pid: u32) {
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

    /// Record a test failure (emits [`SimEvent::TestFailed`]). The event
    /// carries the currently executing statement's span, and the first
    /// failure's span is latched for the CLI summary (see
    /// [`Simulator::first_failure_span`]).
    fn fail(&mut self, text: String) {
        self.failures += 1;
        let time_fs = self.time;
        if self.first_failure_span.is_none() {
            self.first_failure_span = self.cur_span;
        }
        self.emit(SimEvent::TestFailed {
            text,
            time_fs,
            span: self.cur_span,
        });
    }

    // Checkpoint entry points live in sim/ckpt.rs (public surface):
    // save_checkpoint / save_checkpoint_bytes / restore_checkpoint /
    // restore_checkpoint_bytes.

    // ---- signal update + scheduling live in sim/signal.rs ---------------
}
