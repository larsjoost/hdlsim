//! Code generator core: the `Codegen` struct, design header, and the
//! `Sim` struct emission.

use super::assign::compute_schedule;
use super::check::check_caps;
use super::clockdetect::ClockInfo;
use super::wait_edges::{compute_max_wait_edges, has_wait_iff_stmt};
use hdl_ir::elab::Flat;
use hdl_ir::{Edge, Expr, SigId, Stmt};
use hdl_syntax::source::SourceDb;
use std::borrow::Cow;
use std::fmt::Write as _;

fn apply_rewrite<'a>(flat: Cow<'a, Flat>, resolve: fn(&Flat) -> Option<Flat>) -> Cow<'a, Flat> {
    match resolve(flat.as_ref()) {
        Some(rewritten) => Cow::Owned(rewritten),
        None => flat,
    }
}

fn prepare_flat(flat: &Flat) -> Cow<'_, Flat> {
    let flat = apply_rewrite(Cow::Borrowed(flat), super::normalize::normalize);
    // Dynamic-width locals fold only when every call preserves the declared
    // default width; otherwise the original dynamic function stays guarded.
    let flat = apply_rewrite(flat, super::funcall::dynlocal::resolve_dyn_locals);
    let flat = apply_rewrite(flat, super::funcall::dynlocal_growth::resolve);
    let flat = apply_rewrite(flat, super::memgrow::resolve);
    let flat = apply_rewrite(flat, super::pow_one::resolve);
    let flat = apply_rewrite(flat, super::wide_shift::resolve);
    apply_rewrite(flat, super::rotate_wide::resolve)
}

/// Generate a self-contained Rust binary simulating the design.
pub fn generate(
    flat: &Flat,
    top_name: &str,
    db: &SourceDb,
    seed: Option<u64>,
    max_time_fs: u64,
) -> Result<String, String> {
    let prepared = prepare_flat(flat);
    let flat = prepared.as_ref();
    check_caps(flat, db)?;
    // The cause recorder and capability memo are valid for one immutable
    // Flat: reset per pass (tests may run several passes on one thread).
    super::funcall::reject::reset();
    super::funcall::lookup::reset_memo();
    let schedule = compute_schedule(flat)
        .ok_or_else(|| "continuous assign cycle or unclassifiable".to_string())?;
    let max_width =
        super::expr::max_design_width(flat).max(super::funcall::wide::max_slot_width(flat));
    if max_width > 128 {
        return Err(format!("expression width {max_width} (>128)"));
    }
    let ty = if max_width <= 64 { "u64" } else { "u128" };
    let max_wait_edges = compute_max_wait_edges(flat);
    let has_wait_until = flat
        .procs
        .iter()
        .any(|proc| super::check::has_wait_until(&proc.body));
    let has_delayed = super::delayed::has_delayed(flat);
    let wait_iff = flat.procs.iter().any(|proc| has_wait_iff_stmt(&proc.body));
    let mut cg = super::factory::build(
        flat,
        schedule,
        ty,
        max_wait_edges,
        has_wait_until,
        has_delayed,
        wait_iff,
        db,
    );
    cg.rng_seed = super::rng::initial_seed(seed);
    cg.max_time_fs = max_time_fs;
    cg.uses_sva |= cg.pca.has_direct_volatile();
    cg.gen(top_name);
    cg.monitors.finish()?;
    Ok(cg.out)
}

/// Compute the maximum number of edges in any single Wait statement
/// across all processes. Used to size the fixed wait-edge array.
pub struct Codegen<'a> {
    pub flat: &'a Flat,
    pub out: String,
    pub assign_schedule: Vec<usize>,
    /// Integer type for signal values, sized for the widest signal or
    /// intermediate expression.
    pub ty: &'static str,
    /// Maximum number of edges in any single Wait statement. Used to
    /// size the fixed wait-edge array (avoids Vec heap allocation).
    pub max_wait_edges: usize,
    /// Whether any process contains a WaitUntil suspension.
    pub has_wait_until: bool,
    pub has_delayed: bool,
    pub edge_sigs: Vec<SigId>,
    pub force_sigs: Vec<SigId>,
    /// Whether a forced signal has a whole-signal continuous assign.
    /// Such assigns track their last computed value so a release keeps
    /// the forced value until the computed value changes again (the
    /// kernel re-evaluates assigns on input change, not on release).
    pub assign_prev: bool,
    pub uplevel_guards: Vec<super::uplevel_assign::InputGuard>,
    /// Whether any dynamic wait has an edge qualifier.
    pub has_wait_iff: bool,
    /// Expressions referenced by qualified dynamic wait edges.
    pub wait_conds: Vec<Expr>,
    /// Clock info when the design is clock-driven compatible.
    /// When Some, the clock-driven run loop is emitted instead of the
    /// event-driven pump loop.
    pub clock: Option<ClockInfo>,
    pub pca: super::pca::Pca<'a>,
    pub monitors: super::monitor::Monitors<'a>,
    pub current_scope: String,
    /// Source database for resolving statement spans to `file:line: `
    /// prefixes in generated message output (matches the interpreter's
    /// transcript format).
    pub db: &'a hdl_syntax::source::SourceDb,
    /// Initial state for the generated simulator's shared RNG.
    pub rng_seed: u64,
    /// Last simulation time, in femtoseconds, whose events may execute.
    pub max_time_fs: u64,
    /// Resolved `file:line: ` prefix for the statement currently being
    /// emitted (empty when the statement has no span). Set by
    /// `emit_stmt` on `Stmt::Spanned`, prepended to message output.
    pub current_loc: String,
    /// Stack of (outer_label, body_label) for nested For loops.
    /// Used to emit correct break/continue targets.
    pub loop_labels: Vec<(String, String)>,
    /// Counter for generating unique loop label names.
    pub loop_counter: usize,
    /// Set when any expression uses Div/Mod/Rem — the generated binary
    /// then carries the hdl_div/hdl_rem helpers (div-by-zero stops the
    /// sim like the interpreter's math fault). Cell because gen_expr
    /// takes &self.
    pub uses_divrem: std::cell::Cell<bool>,
    /// Set when display formatting needs grouped, binary, or character helpers.
    pub uses_display_helpers: std::cell::Cell<bool>,
    pub uses_string: std::cell::Cell<bool>,
    /// Set when a report message uses a dynamic string slice — the
    /// generated binary then carries the hdl_sel_string helper.
    pub uses_sel_string: std::cell::Cell<bool>,
    /// Set when a report message uses 'image — the generated binary
    /// then carries the hdl_image runtime formatting helper.
    pub uses_image: std::cell::Cell<bool>,
    /// Set when a report message uses radix string formatting.
    pub uses_radix: std::cell::Cell<bool>,
    /// Set when a dynamic part-select needs the runtime clamp/mask helper.
    pub uses_dynamic_sel: std::cell::Cell<bool>,
    /// Set when a dynamic part-select write needs the runtime RMW helper.
    pub uses_dynamic_sel_write: std::cell::Cell<bool>,
    /// Set when an exact streaming reversal needs the runtime helper.
    pub uses_stream: std::cell::Cell<bool>,
    /// Set when `$random`/`$urandom` needs the xorshift64* RNG helper.
    pub uses_rng: std::cell::Cell<bool>,
    /// Set when a `$const_idx` base literal exceeds 128 bits and needs
    /// the chunked-read helper.
    pub uses_wide_const_idx: std::cell::Cell<bool>,
    /// Set when any real-typed expression needs the FTZ helper.
    pub uses_real: std::cell::Cell<bool>,
    /// Set when a $readmemh/$readmemb call needs the runtime file-parse helper.
    pub uses_readmem_helper: std::cell::Cell<bool>,
    pub uses_sva: bool,
    /// Read-only materialized-constant memories (`__const_<name>`), emitted
    /// as plain Rust arrays initialized once at construction:
    /// (sig_id, field_name, depth, elem_width).
    pub const_mems: Vec<(hdl_ir::SigId, String, usize, usize)>,
    /// Wide signals (>128 bits, non-const-mem) stored as chunked
    /// `Vec<u64>` in `self.wide`. The wide index is the position here.
    pub wide_sigs: Vec<super::wide::WideSignal>,
    /// When generating a function body, maps slot IDs to Rust variable
    /// names so `Expr::Sig(slot)` reads/writes locals rather than
    /// `self.sig[...]`. `None` during process/assign codegen.
    pub func_slot_names: Option<Vec<String>>,
    /// When generating a function body, the bit width of each slot.
    /// Parallel to `func_slot_names`.
    pub func_slot_widths: Option<Vec<usize>>,
    /// Index of the function whose body is being generated, used to resolve
    /// nested calls to earlier functions or later leaves.
    pub func_call_index: Option<usize>,
}

/// A segment of a stateful process: inline statements + how it suspends.
pub struct Segment {
    pub stmts: Vec<Stmt>,
    pub suspend: Suspend,
}

/// Condition, wake edges, and optional timeout for a WaitUntil suspension.
#[derive(Clone)]
pub struct WaitUntilSpec {
    pub cond: Option<Expr>,
    pub edges: Vec<Edge>,
    pub timeout: Option<Expr>,
}

pub enum Suspend {
    None,
    Delay(u64),
    Wait(Vec<Edge>),
    WaitUntil(WaitUntilSpec),
    WaitUntilCheck(WaitUntilSpec),
    Branch {
        cond: Expr,
        else_target: usize,
    },
    Goto(usize),
    Case {
        expr: Expr,
        arms: Vec<(Vec<Expr>, usize)>,
        default_target: usize,
    },
    ForCond {
        cond: Expr,
        body_target: usize,
        exit_target: usize,
    },
    /// Repeat loop back-edge: decrement count, jump to target segment.
    RepeatBack {
        target: usize,
        count_idx: usize,
    },
}

impl Codegen<'_> {
    pub fn gen(&mut self, top_name: &str) {
        self.emit_header(top_name);
        self.emit_struct();
        super::funcall::emit_functions(self);
        super::funcall::proc::emit_procedures(self);
        self.emit_processes();
        let schedule = self.assign_schedule.clone();
        self.emit_assigns(&schedule);
        if let Some(clock) = self.clock.clone() {
            self.emit_clock_run_loop(&clock);
        } else {
            self.emit_run_loop();
        }
        self.emit_math_helpers();
        self.emit_real_helpers();
        self.emit_display_helpers();
        self.emit_string_helper();
        self.emit_image_helper();
        self.emit_radix_helper();
        self.emit_dynamic_sel_helper();
        self.emit_dynamic_sel_write_helper();
        self.emit_stream_helper();
        self.emit_rng_helper();
        self.emit_wide_helpers();
        self.emit_wide_const_idx_helper();
        self.emit_readmem_helper();
        self.emit_delayed_helper();
        self.emit_sva_helper();
        self.emit_main();
    }

    /// Emit division helpers after expression codegen settles uses_divrem.
    /// Division by zero stops the sim with exit code 1; signed variants
    /// use i128 operands and divisor-signed modulo semantics.
    fn emit_math_helpers(&mut self) {
        if !self.uses_divrem.get() {
            return;
        }
        let ty = self.ty;
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        self.emit_div_fault();
        for (name, arg_ty, body) in [
            ("hdl_div", ty, "a / b"),
            ("hdl_rem", ty, "a % b"),
            ("hdl_sdiv", "i128", "a / b"),
            ("hdl_srem", "i128", "a % b"),
        ] {
            self.emit_div_helper(name, arg_ty, body);
        }
        self.emit_signed_mod_helper();
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    /// Emit the flush-to-zero (FTZ) helper for real arithmetic.
    /// GHDL-compatible: subnormal results in (0, 2^-1023) flush to zero.
    fn emit_real_helpers(&mut self) {
        if !self.uses_real.get() {
            return;
        }
        writeln!(self.out, "#[inline(always)]").expect("write to String is infallible");
        writeln!(self.out, "fn hdl_ftz(r: f64) -> f64 {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "    if r != 0.0 && r.abs() < 2.0_f64.powi(-1023) {{ 0.0_f64.copysign(r) }} else {{ r }}"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_div_fault(&mut self) {
        writeln!(self.out, "    fn div_fault(&mut self) {{")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "        eprintln!(\"error: integer division by zero at t={{}}fs — simulation stopped\", self.time);"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        std::process::exit(1);")
            .expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
    }

    fn emit_div_helper(&mut self, name: &str, arg_ty: &str, body: &str) {
        writeln!(
            self.out,
            "    fn {name}(&mut self, a: {arg_ty}, b: {arg_ty}) -> {arg_ty} {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        if b == 0 {{ self.div_fault(); 0 }} else {{ {body} }}"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
    }

    fn emit_signed_mod_helper(&mut self) {
        writeln!(
            self.out,
            "    fn hdl_smod(&mut self, a: i128, b: i128) -> i128 {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        if b == 0 {{ self.div_fault(); return 0; }}"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let r = a % b;").expect("write to String is infallible");
        writeln!(
            self.out,
            "        if r != 0 && ((r < 0) != (b < 0)) {{ r + b }} else {{ r }}"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
    }

    fn emit_header(&mut self, top_name: &str) {
        writeln!(self.out, "// Auto-generated by hdlsim (AOT). Do not edit.")
            .expect("write to String is infallible");
        writeln!(self.out, "// Design: {top_name}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
        writeln!(self.out, "use std::cell::Cell;").expect("write to String is infallible");
        writeln!(self.out, "use std::collections::BTreeMap;")
            .expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
        writeln!(self.out, "const MAX_FN_DEPTH: u64 = 10_000;")
            .expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
        if self.aot_4state() {
            self.emit_sv_struct();
        }
    }

    pub fn sig_init(&self, i: usize) -> u128 {
        let sid = i as hdl_ir::SigId;
        if super::const_mem::is_const_mem(self.flat, sid) || super::wide::is_wide(self.flat, sid) {
            return 0;
        }
        self.flat.signals[i]
            .init
            .as_ref()
            .map(value_to_u128)
            .unwrap_or(0)
    }

    /// Wide index of a signal, if it uses chunked wide storage.
    pub fn wide_index(&self, sid: hdl_ir::SigId) -> Option<usize> {
        self.wide_sigs.iter().position(|w| w.sid == sid)
    }

    /// Total storage width of a signal: element width × depth for
    /// memories, plain width otherwise. The flat `self.sig[sid]` slot
    /// holds this many bits.
    pub fn sig_total_width(&self, sid: u32) -> usize {
        super::const_mem::mem_flat_width(self.flat, sid)
    }

    fn emit_struct(&mut self) {
        let n_sig = self.flat.signals.len();
        let n_proc = self.flat.procs.len();
        let n_repeats = self.count_repeats();
        if self.has_wait_until || self.has_delayed {
            self.emit_event_types();
        }
        self.emit_struct_fields(n_sig, n_proc, n_repeats);
        self.emit_struct_ctor(n_sig, n_proc, n_repeats);
    }

    fn emit_event_field(&mut self) {
        let event_ty = if self.has_wait_until || self.has_delayed {
            "Event"
        } else {
            "usize"
        };
        writeln!(self.out, "    events: BTreeMap<u64, Vec<{event_ty}>>,")
            .expect("write to String is infallible");
    }

    fn emit_struct_fields(&mut self, n_sig: usize, n_proc: usize, n_repeats: usize) {
        let ty = self.ty;
        writeln!(self.out, "struct Sim {{").expect("write to String is infallible");
        writeln!(self.out, "    time: u64,").expect("write to String is infallible");
        writeln!(self.out, "    sig: [{ty}; {n_sig}],").expect("write to String is infallible");
        writeln!(self.out, "    sig_prev: [{ty}; {n_sig}],")
            .expect("write to String is infallible");
        if self.aot_4state() {
            self.emit_sig_prev_x_field(n_sig);
        }
        writeln!(self.out, "    sig_nba: [Option<{ty}>; {n_sig}],")
            .expect("write to String is infallible");
        if self.aot_4state() {
            self.emit_sig_x_field(n_sig);
            self.emit_sig_nba_x_field(n_sig);
        }
        self.emit_force_fields(n_sig);
        self.emit_assign_prev_field();
        super::uplevel_assign::emit_fields(self);
        self.emit_edge_fields();
        self.emit_pca_fields();
        self.emit_monitor_fields();
        self.emit_event_field();
        writeln!(self.out, "    pc: [usize; {n_proc}],").expect("write to String is infallible");
        self.emit_wait_fields(n_proc);
        writeln!(self.out, "    cur_gen: u64,").expect("write to String is infallible");
        writeln!(self.out, "    rng_state: Cell<u64>,").expect("write to String is infallible");
        writeln!(self.out, "    fn_depth: Cell<u64>,").expect("write to String is infallible");
        writeln!(self.out, "    repeat_counts: [{ty}; {n_repeats}],")
            .expect("write to String is infallible");
        self.emit_const_mem_fields();
        if !self.wide_sigs.is_empty() {
            writeln!(self.out, "    wide: Vec<Vec<u64>>,").expect("write to String is infallible");
            writeln!(self.out, "    wide_nba: Vec<Option<Vec<u64>>>,")
                .expect("write to String is infallible");
        }
        self.emit_wide_event_field();
        writeln!(self.out, "    finished: bool,").expect("write to String is infallible");
        writeln!(self.out, "    exit_code: i32,").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn emit_struct_ctor(&mut self, n_sig: usize, n_proc: usize, n_repeats: usize) {
        let ty = self.ty;
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(self.out, "    fn new() -> Self {{").expect("write to String is infallible");
        writeln!(self.out, "        let sig: [{ty}; {n_sig}] = [")
            .expect("write to String is infallible");
        for i in 0..n_sig {
            writeln!(self.out, "            {},", self.sig_init(i))
                .expect("write to String is infallible");
        }
        writeln!(self.out, "        ];").expect("write to String is infallible");
        if self.aot_4state() {
            self.emit_sig_x_array(n_sig);
        }
        writeln!(self.out, "        Sim {{").expect("write to String is infallible");
        writeln!(self.out, "            time: 0,").expect("write to String is infallible");
        writeln!(self.out, "            sig,").expect("write to String is infallible");
        writeln!(self.out, "            sig_prev: sig,").expect("write to String is infallible");
        if self.aot_4state() {
            self.emit_sig_prev_x_entry();
        }
        writeln!(self.out, "            sig_nba: [None; {n_sig}],")
            .expect("write to String is infallible");
        if self.aot_4state() {
            self.emit_sig_x_entry();
            self.emit_sig_nba_x_entry(n_sig);
        }
        self.emit_force_ctor(n_sig);
        self.emit_assign_prev_ctor();
        super::uplevel_assign::emit_ctor(self);
        self.emit_edge_ctor();
        self.emit_pca_ctor();
        self.emit_monitor_ctor();
        writeln!(self.out, "            events: BTreeMap::new(),")
            .expect("write to String is infallible");
        writeln!(self.out, "            pc: [0; {n_proc}],")
            .expect("write to String is infallible");
        self.emit_wait_ctor(n_proc);
        self.emit_sim_ctor_tail(n_repeats);
    }

    fn emit_sim_ctor_tail(&mut self, n_repeats: usize) {
        writeln!(self.out, "            cur_gen: 1,").expect("write to String is infallible");
        writeln!(
            self.out,
            "            rng_state: Cell::new({}),",
            self.rng_seed
        )
        .expect("write to String is infallible");
        writeln!(self.out, "            fn_depth: Cell::new(0),")
            .expect("write to String is infallible");
        writeln!(self.out, "            repeat_counts: [0; {n_repeats}],")
            .expect("write to String is infallible");
        self.emit_const_mem_ctor();
        self.emit_wide_ctor();
        self.emit_wide_event_ctor();
        writeln!(self.out, "            finished: false,").expect("write to String is infallible");
        writeln!(self.out, "            exit_code: 0,").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
        writeln!(
            self.out,
            "    fn call_guard<R>(&self, f: impl FnOnce() -> R) -> R {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        self.fn_depth.set(self.fn_depth.get() + 1);"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        if self.fn_depth.get() > MAX_FN_DEPTH {{")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "            panic!(\"AOT runaway recursion: fn_depth > {{}}\", MAX_FN_DEPTH);"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(self.out, "        let r = f();").expect("write to String is infallible");
        writeln!(
            self.out,
            "        self.fn_depth.set(self.fn_depth.get() - 1);"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        r").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    fn count_repeats(&self) -> usize {
        let mut count = 0;
        for proc in &self.flat.procs {
            count_repeats_stmt(&proc.body, &mut count);
        }
        count
    }
}

pub fn count_repeats_stmt(s: &Stmt, count: &mut usize) {
    match s {
        Stmt::Spanned { inner, .. } => count_repeats_stmt(inner, count),
        Stmt::Block(ss) => {
            for s in ss {
                count_repeats_stmt(s, count);
            }
        }
        Stmt::If { then, els, .. } => {
            count_repeats_stmt(then, count);
            if let Some(e) = els {
                count_repeats_stmt(e, count);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                count_repeats_stmt(body, count);
            }
            if let Some(d) = default {
                count_repeats_stmt(d, count);
            }
        }
        Stmt::For {
            init, step, body, ..
        } => {
            count_repeats_stmt(init, count);
            count_repeats_stmt(body, count);
            count_repeats_stmt(step, count);
        }
        Stmt::Repeat { body, .. } => {
            *count += 1;
            count_repeats_stmt(body, count);
        }
        Stmt::Delay { stmt, .. } => count_repeats_stmt(stmt, count),
        Stmt::Wait { body, .. } => count_repeats_stmt(body, count),
        _ => {}
    }
}

/// Extract a u128 from a Value (2-state: only V0/V1 bits considered).
/// Bits beyond 128 are truncated. Used at codegen time for signal init
/// values and expression literals.
pub fn value_to_u128(v: &hdl_ir::Value) -> u128 {
    let bits = v.bits();
    let mut result: u128 = 0;
    for (i, b) in bits.iter().enumerate().take(128) {
        if *b == hdl_ir::value::V1 {
            result |= 1u128 << i;
        }
    }
    result
}
