//! Simulator construction: the pre-allocation footprint guard and
//! [`Simulator::new`]'s design-sized tables (signal values, memories, the
//! function registry, and the initial sensitivity index).
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::{ProcRt, Simulator};
use hdl_ir::elab::{Flat, FlatSigId};
use hdl_ir::value::Value;
use hdl_ir::{Edge, EdgeKind, Expr, Sens, Stmt};
use hdl_syntax::expect_invariant;
use std::collections::HashMap;

/// `$random`'s built-in seed (also the default for `--seed 0`).
pub(super) const DEFAULT_RNG_SEED: u64 = 0x243F6A8885A308D3;

impl Simulator {
    /// Pre-allocation guard for [`Simulator::new`]: estimate each signal's
    /// footprint (a `Value` costs ~1 byte per bit; a memory repeats that per
    /// word) and refuse before touching the allocator when a single signal
    /// — or the total, when `--max-mem-mb` is set — would exceed its
    /// cap. The error names the largest allocators so the design can be
    /// fixed: a width or depth in the GiB range is almost always a generic
    /// or range that did not elaborate (an unpropagated generic-map actual,
    /// a null range underflowing), and allocating it would otherwise abort
    /// or be OOM-killed (exit 137) before any RSS-based guard could run.
    ///
    /// Caps: `--max-signal-mb` per signal (default 4096 MiB — far above
    /// any legitimate unit-test or DUT sim, far below the runaway 2³²-width
    /// class); `--max-mem-mb` (shared with the peak-RSS guard) for the
    /// total, only when set.
    pub fn alloc_report(flat: &Flat) -> Result<(), String> {
        let per_signal_limit = crate::meminfo::signal_limit_bytes();
        // Shared with the peak-RSS guard: `--max-mem-mb`, unset or zero
        // disables the total check.
        let total_limit = crate::meminfo::mem_limit_kb().map(|kb| kb * 1024);
        Self::alloc_report_with_caps(flat, per_signal_limit, total_limit)
    }

    /// `alloc_report` with explicit caps (bytes); the env-reading wrapper
    /// keeps this testable.
    fn alloc_report_with_caps(
        flat: &Flat,
        per_signal_limit: u64,
        total_limit: Option<u64>,
    ) -> Result<(), String> {
        let mut ests = Self::alloc_footprints(flat);
        let total: u64 = ests.iter().map(|(e, _)| *e).sum();
        let over_signal = ests.iter().any(|(e, _)| *e > per_signal_limit);
        let over_total = total_limit.is_some_and(|l| total > l);
        if !over_signal && !over_total {
            return Ok(());
        }
        ests.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        Err(Self::alloc_error_report(
            flat,
            &ests,
            over_signal,
            total,
            per_signal_limit,
            total_limit,
        ))
    }

    /// Per-signal allocation estimate: bytes of one stored word (the
    /// `Value` header, ~24 bytes, plus 1 byte per bit) times the word
    /// count (memories repeat it per word — even a 1-bit memory at 2³²
    /// words is ~96 GiB of headers alone).
    fn alloc_footprints(flat: &Flat) -> Vec<(u64, usize)> {
        flat.signals
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let bytes_per_word = 24 + s.width.max(1) as u64;
                let words = s.mem.unwrap_or(0) as u64 + 1;
                (bytes_per_word.saturating_mul(words), i)
            })
            .collect()
    }

    /// The actionable "largest allocators" error naming the top signals and
    /// the likely unelaborated generic/range cause.
    fn alloc_error_report(
        flat: &Flat,
        ests: &[(u64, usize)],
        over_signal: bool,
        total: u64,
        per_signal_limit: u64,
        total_limit: Option<u64>,
    ) -> String {
        let mut report = String::new();
        if over_signal {
            report.push_str(&format!(
                "error: sim-init would allocate more than {} MB for a single signal \
                 (--max-signal-mb {}); largest allocators:\n",
                per_signal_limit / 1024 / 1024,
                per_signal_limit / 1024 / 1024
            ));
        } else {
            report.push_str(&format!(
                "error: sim-init would allocate ~{} MB (--max-mem-mb {}); \
                 largest allocators:\n",
                total / 1024 / 1024,
                expect_invariant!(total_limit, "over_total implies total_limit is Some")
                    / 1024
                    / 1024
            ));
        }
        for (e, i) in ests.iter().take(8) {
            let s = &flat.signals[*i];
            report.push_str(&format!(
                "  {} : width {} bits, {} words, ~{} MB\n",
                s.name,
                s.width,
                s.mem.unwrap_or(0),
                (e / 1024 / 1024).max(1)
            ));
        }
        report.push_str(
            "a width or depth this large usually means a generic or range that did not \
             elaborate — check the generic map actuals of the instances above \
             (`hdlsim debug --dump` shows the elaborated widths); raise \
             --max-signal-mb / --max-mem-mb only if the design is \
             genuinely this big\n",
        );
        report
    }

    /// Build the simulator for `flat`: design-sized tables plus the
    /// non-default scalar configuration (RNG seed, runaway budgets, memory
    /// guard), then the function registry and the initial sensitivity
    /// index.
    pub fn new(flat: Flat) -> Simulator {
        let time_precision_fs = flat.time_precision_fs.max(1);
        let mut sim = Simulator {
            flat,
            ..Simulator::default()
        };
        sim.time_precision_fs = time_precision_fs;
        sim.init_design_tables();
        sim.init_scalar_defaults();
        sim.prev = sim.vals.clone();
        sim.init_sig_history();
        sim.init_func_registry();
        sim.init_proc_sensitivity();
        sim.build_stmt_arena();
        sim
    }

    /// Initialize the `'delayed(T)` value history — but ONLY for signals
    /// the design actually reads with `'delayed`. Scanning every assign
    /// RHS/LHS, process body, and function body for `$delayed` calls at
    /// build time keeps `set_sig_force` free of history recording for the
    /// (overwhelmingly common) designs that never use the attribute. The
    /// inner Vec stays empty for other signals, and `set_sig_force` gates
    /// on `!sig_history[sig].is_empty()`.
    fn init_sig_history(&mut self) {
        let n = self.flat.signals.len();
        let mut needs: Vec<bool> = vec![false; n];
        let scan_expr = |e: &Expr, needs: &mut Vec<bool>| {
            collect_delayed_sigs(e, needs);
        };
        for a in &self.flat.assigns {
            scan_expr(&a.lhs, &mut needs);
            scan_expr(&a.rhs, &mut needs);
        }
        for p in &self.flat.procs {
            collect_delayed_sigs_stmt(&p.body, &mut needs);
        }
        for f in &self.flat.functions {
            collect_delayed_sigs_stmt(&f.body, &mut needs);
        }
        self.sig_history = (0..n)
            .map(|i| {
                if needs[i] {
                    vec![(0, self.vals[i].clone())]
                } else {
                    Vec::new()
                }
            })
            .collect();
    }

    /// The design-sized tables: per-signal value/epoch/memory/driver
    /// storage and per-process park/queue bookkeeping, plus the
    /// `__objmem_` class-object table.
    fn init_design_tables(&mut self) {
        let n = self.flat.signals.len();
        let np = self.flat.procs.len();
        self.vals = init_vals(&self.flat);
        self.sig_evt = vec![0; n];
        self.forced = vec![None; n];
        self.sig_internal = self
            .flat
            .signals
            .iter()
            .map(|s| {
                s.name
                    .rsplit('.')
                    .next()
                    .is_some_and(|n| n.starts_with("__"))
            })
            .collect();
        self.mems = init_mems(&self.flat);
        self.is_mem = self.flat.signals.iter().map(|s| s.mem.is_some()).collect();
        self.last_driver = vec![None; n];
        self.parked = vec![false; np];
        self.saved_sens = vec![Vec::new(); np];
        self.sens_index = vec![Vec::new(); n];
        self.arm_gen = vec![0; np];
        self.park_seq = 0;
        self.in_active = vec![false; np];
        self.objmem = build_objmem(&self.flat);
        self.fold_proc_dyn_locals();
    }

    /// Process-local variables with runtime-valued array constraints:
    /// the subtype is fixed at elaboration (LRM 1076 §12.3), so the
    /// signals' initial values are the contract. Fold the recorded
    /// bit-width with them and re-evaluate the init over the folded
    /// width, in registration order (a later variable's constraint may
    /// read an earlier one's `'length`). An unfolded or oversized width
    /// keeps the registration fallback (the body folds to X on use).
    /// After the table build: the width expr evaluates through the
    /// normal signal-read paths, which consult `is_mem`/`vals`.
    fn fold_proc_dyn_locals(&mut self) {
        for (id, wexpr, iexpr) in self.flat.proc_dyn_locals.clone() {
            let Some(w) = self
                .eval_expr(&wexpr, None)
                .to_u64()
                .filter(|w| *w <= 1 << 24)
            else {
                continue;
            };
            let iv = iexpr.as_ref().map(|e| self.eval_expr(e, None));
            self.vals[id as usize] = match iv {
                Some(v) => v.resize(w.max(1) as usize),
                None => Value::x(w.max(1) as usize),
            };
            // Publish the folded width on the flat signal itself: the
            // whole-object assign paths fit the value to
            // `flat.signals[].width` (the element-width fallback here), so
            // without it the first whole copy shrinks the slot back to 1
            // bit and every element window drops.
            self.flat.signals[id as usize].width = w.max(1) as usize;
        }
    }

    /// The scalar fields whose defaults differ from `Default`: the built-in
    /// RNG seed, the "no object" handle sentinel, and the runaway budgets
    /// (see the corresponding `set_*` overrides).
    fn init_scalar_defaults(&mut self) {
        self.rng.set(DEFAULT_RNG_SEED);
        self.cur_obj.set(u64::MAX);
        self.interrupt_rc = 130;
        self.max_proc_steps = 100_000_000;
        self.max_func_depth = 200;
        self.max_fn_calls = 100_000_000;
        self.max_mem_kb = crate::meminfo::mem_limit_kb();
        // Stable-tree gate for the bytecode cache (sim/bytecode.rs): on
        // unless a per-call clone context disarms it.
        self.stable_trees.set(true);
    }

    /// Register `flat.functions` by lowercase name. Overloads share a bare
    /// name, so lookups with several candidates resolve by formal count
    /// (`func_match`).
    fn init_func_registry(&mut self) {
        for (i, f) in self.flat.functions.iter().enumerate() {
            let cands = self.funcs.entry(f.name.to_ascii_lowercase()).or_default();
            // Stub shape: an interface-only spec declaration lowered without
            // a body (`Stmt::Null` or an empty block). Elaboration already
            // merges a spec stub with its same-signature body; what can
            // still coexist here are GENUINE overloads sharing a formal
            // count (`conv_float(integer)` vs `conv_float(unsigned)`), which
            // width dispatch separates at the call site. A body replaces a
            // stub of the same formal count; a stub never displaces a body.
            Self::registry_push(cands, i, &self.flat.functions, f.arity);
            // Bare-name fallback: a unit-local function registers under its
            // unit-qualified key (vhdl_lower's `unit_fn_key`), but a
            // cross-file caller lowers against a fresh scope and emits the
            // bare name. Alias qualified entries under the bare suffix so
            // that late-bound shape still resolves; same-name candidates
            // merge and width dispatch separates them, exactly like the
            // pre-scoping collision behavior.
            if let Some((_, bare)) = f.name.split_once('\u{1f}') {
                let bc = self.funcs.entry(bare.to_ascii_lowercase()).or_default();
                if !bc.contains(&i) {
                    Self::registry_push(bc, i, &self.flat.functions, f.arity);
                }
            }
        }
    }

    /// One registry-entry push with the stub rules (see
    /// `init_func_registry`): a body replaces a stub of the same formal
    /// count; a stub never displaces a body. `arity` is the incoming
    /// function's formal count, `funcs` the flat pool.
    fn registry_push(
        cands: &mut Vec<usize>,
        i: usize,
        funcs: &[hdl_ir::elab::FlatFunc],
        arity: usize,
    ) {
        let is_stub = |j: usize| match funcs[j].body.as_ref() {
            Stmt::Null => true,
            Stmt::Block(ss) => ss.is_empty(),
            _ => false,
        };
        if is_stub(i)
            && cands
                .iter()
                .any(|&j| funcs[j].arity == arity && !is_stub(j))
        {
            return;
        }
        match cands
            .iter()
            .position(|&j| funcs[j].arity == arity && is_stub(j))
        {
            Some(pos) => cands[pos] = i,
            None => cands.push(i),
        }
    }

    /// Per-process runtime frames and the initial sensitivity state: every
    /// process starts non-parked, waking on its declared list (or the
    /// signals its body reads for `sens all`), indexed in `sens_index` for
    /// O(fanout) wake scheduling.
    fn init_proc_sensitivity(&mut self) {
        self.proc_rt = (0..self.flat.procs.len())
            .map(|_| ProcRt::default())
            .collect();
        for (pid, p) in self.flat.procs.iter().enumerate() {
            let list: Vec<Edge> = match &p.sens {
                Sens::List(es) => {
                    // Keep `proc_all` index-aligned with `procs`.
                    self.proc_all.push(Vec::new());
                    es.clone()
                }
                // `sens all`: wake on any signal the body reads — dedup the
                // read set into `proc_all` (the SV `@*` restart set) and
                // build the any-edge wake list.
                Sens::All => {
                    let mut sigs = Vec::new();
                    p.body.collect_sigs(&mut sigs);
                    sigs.sort_unstable();
                    sigs.dedup();
                    self.proc_all
                        .push(sigs.iter().map(|s| *s as FlatSigId).collect());
                    sigs.iter()
                        .map(|s| Edge {
                            sig: *s,
                            kind: EdgeKind::Any,
                            iff: None,
                        })
                        .collect()
                }
            };
            // Non-parked processes wake on their declared sensitivity; the
            // generation-0 entry stays armed for the process's whole life
            // (park adds higher-generation wait entries without removing
            // these — see `sens.rs`).
            for e in &list {
                self.sens_index[e.sig as usize].push((pid as u32, 0));
            }
            self.cur_sens.push(list.clone());
            self.proc_sens.push(list);
        }
    }
}

/// Collect signals read through `$delayed(sig, T)` calls in an expression
/// tree, marking them in `needs`. The first argument of `$delayed` is the
/// signal expression; only a bare `Expr::Sig` root is tracked (a computed
/// signal expression reads `$delayed` as X at eval time anyway — see
/// `eval_delayed`).
fn collect_delayed_sigs(e: &Expr, needs: &mut Vec<bool>) {
    match e {
        Expr::Call { name, args, .. } if name == "$delayed" => {
            if let Some(Expr::Sig(s)) = args.first() {
                if (*s as usize) < needs.len() {
                    needs[*s as usize] = true;
                }
            }
            for a in args {
                collect_delayed_sigs(a, needs);
            }
        }
        Expr::Call { args, shapes, .. } => {
            for a in args {
                collect_delayed_sigs(a, needs);
            }
            for b in shapes {
                collect_delayed_sigs(&b.lo, needs);
                collect_delayed_sigs(&b.asc, needs);
                for (lo, n) in &b.dims {
                    collect_delayed_sigs(lo, needs);
                    collect_delayed_sigs(n, needs);
                }
            }
        }
        Expr::Lit(_) | Expr::Real(_) | Expr::Hier(_) | Expr::Sig(_) => {}
        Expr::SigAttr { .. } => {}
        Expr::Bin { l, r, .. } => {
            collect_delayed_sigs(l, needs);
            collect_delayed_sigs(r, needs);
        }
        Expr::Un { e, .. } => collect_delayed_sigs(e, needs),
        Expr::Cond { c, t, e } => {
            collect_delayed_sigs(c, needs);
            collect_delayed_sigs(t, needs);
            collect_delayed_sigs(e, needs);
        }
        Expr::Stream { e, .. } => collect_delayed_sigs(e, needs),
        Expr::Concat(parts) => {
            for p in parts {
                collect_delayed_sigs(p, needs);
            }
        }
        Expr::Replicate { count, e } => {
            collect_delayed_sigs(count, needs);
            collect_delayed_sigs(e, needs);
        }
        Expr::Sel { e, msb, lsb } => {
            collect_delayed_sigs(e, needs);
            collect_delayed_sigs(msb, needs);
            collect_delayed_sigs(lsb, needs);
        }
        Expr::Idx { e, i } => {
            collect_delayed_sigs(e, needs);
            collect_delayed_sigs(i, needs);
        }
        Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. }
        | Expr::Signed(e) => collect_delayed_sigs(e, needs),
    }
}

/// Walk a statement tree for `$delayed` calls in any expression position.
fn collect_delayed_sigs_stmt(s: &Stmt, needs: &mut Vec<bool>) {
    match s {
        Stmt::Spanned { inner, .. } => collect_delayed_sigs_stmt(inner, needs),
        Stmt::Return(e) => collect_delayed_sigs(e, needs),
        Stmt::ExprStmt(e) => collect_delayed_sigs(e, needs),
        Stmt::Block(ss) => {
            for s in ss {
                collect_delayed_sigs_stmt(s, needs);
            }
        }
        Stmt::If { cond, then, els } => {
            collect_delayed_sigs(cond, needs);
            collect_delayed_sigs_stmt(then, needs);
            if let Some(e) = els {
                collect_delayed_sigs_stmt(e, needs);
            }
        }
        Stmt::Case {
            expr,
            items,
            default,
            ..
        } => {
            collect_delayed_sigs(expr, needs);
            for (conds, body) in items {
                for c in conds {
                    collect_delayed_sigs(c, needs);
                }
                collect_delayed_sigs_stmt(body, needs);
            }
            if let Some(d) = default {
                collect_delayed_sigs_stmt(d, needs);
            }
        }
        Stmt::Assign { lhs, rhs, .. } | Stmt::ProcContAssign { lhs, rhs } => {
            collect_delayed_sigs(lhs, needs);
            collect_delayed_sigs(rhs, needs);
        }
        Stmt::AssignDelayed {
            lhs, rhs, delay, ..
        } => {
            collect_delayed_sigs(lhs, needs);
            collect_delayed_sigs(rhs, needs);
            collect_delayed_sigs(delay, needs);
        }
        Stmt::Deassign { lhs } => collect_delayed_sigs(lhs, needs),
        Stmt::Delay { .. } | Stmt::Null | Stmt::Break { .. } | Stmt::Continue { .. } => {}
        Stmt::Wait { sens, body } => {
            for e in sens {
                if let Some(iff) = &e.iff {
                    collect_delayed_sigs(iff, needs);
                }
            }
            collect_delayed_sigs_stmt(body, needs);
        }
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => {
            if let Some(c) = cond {
                collect_delayed_sigs(c, needs);
            }
            for e in sens {
                if let Some(iff) = &e.iff {
                    collect_delayed_sigs(iff, needs);
                }
            }
            if let Some(t) = timeout {
                collect_delayed_sigs(t, needs);
            }
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => {
            collect_delayed_sigs_stmt(init, needs);
            collect_delayed_sigs(cond, needs);
            collect_delayed_sigs_stmt(step, needs);
            collect_delayed_sigs_stmt(body, needs);
        }
        Stmt::Repeat { count, body } => {
            collect_delayed_sigs(count, needs);
            collect_delayed_sigs_stmt(body, needs);
        }
        Stmt::SysCall { args, shapes, .. } => {
            for a in args {
                collect_delayed_sigs(a, needs);
            }
            for b in shapes {
                collect_delayed_sigs(&b.lo, needs);
                collect_delayed_sigs(&b.asc, needs);
            }
        }
    }
}

/// Initial signal values: the elaborated init or X at the signal width.
/// A `Real` signal's value carries the real marker even without an
/// elaborated init — `Value::slice` clears the marker, and a 64-bit
/// element/field slice of an unmarked real blob would read as its raw
/// bit pattern instead of the f64 (dynamic `arr(j)` reads in loops).
fn init_vals(flat: &Flat) -> Vec<Value> {
    flat.signals
        .iter()
        .map(|s| {
            let w = s.width.max(1);
            let mut v = s.init.clone().unwrap_or_else(|| Value::x(w));
            // The declared width is the slot's contract: an init built at a
            // narrower width (a nested-aggregate initializer const-evaled at
            // a coarser shape) must not shrink the live slot, or every
            // element window past the init's bits drops.
            if v.width() != w {
                v = v.resize(w);
            }
            if s.kind == hdl_ir::SigKind::Real {
                v.real = true;
            }
            v
        })
        .collect()
}

/// Initial memory contents: with a wide-enough init value, element 0 is the
/// most significant part of the flat init value (aggregates pack parts[0]
/// at the top); otherwise the declared depth of X.
fn init_mems(flat: &Flat) -> Vec<Vec<Value>> {
    flat.signals
        .iter()
        .map(|s| match s.mem {
            Some(depth) => match &s.init {
                Some(v) if v.width() >= s.width.max(1) * depth => {
                    let w = s.width.max(1);
                    let total = v.width();
                    let real = s.kind == hdl_ir::SigKind::Real;
                    (0..depth)
                        .map(|i| {
                            let mut word = v.slice(total - 1 - i * w, total - (i + 1) * w);
                            if real {
                                word.real = true;
                            }
                            word
                        })
                        .collect()
                }
                _ => {
                    let mut x = Value::x(s.width.max(1));
                    if s.kind == hdl_ir::SigKind::Real {
                        x.real = true;
                    }
                    vec![x; depth]
                }
            },
            None => Vec::new(),
        })
        .collect()
}

/// Object memory signal per SV class: class name → `__objmem_<Class>` (used
/// for the object word width).
fn build_objmem(flat: &Flat) -> HashMap<String, FlatSigId> {
    flat.signals
        .iter()
        .enumerate()
        .filter(|(_, s)| s.name.starts_with("__objmem_"))
        .map(|(i, s)| (s.name["__objmem_".len()..].to_string(), i as FlatSigId))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hdl_ir::elab::FlatSig;
    use hdl_ir::SigKind;

    fn flat_with(widths_mems: &[(usize, Option<usize>)]) -> Flat {
        Flat {
            elem_dims: HashMap::new(),
            index_enums: HashMap::new(),
            proc_dyn_locals: Vec::new(),
            signals: widths_mems
                .iter()
                .map(|(w, d)| FlatSig {
                    name: "s".to_string(),
                    width: *w,
                    kind: SigKind::Wire,
                    init: None,
                    mem: *d,
                    scope: 0,
                    signed: false,
                    real_ranges: Vec::new(),
                    res_fn: None,
                    dims: Vec::new(),
                    is_vhdl: false,
                })
                .collect(),
            procs: Vec::new(),
            assigns: Vec::new(),
            functions: Vec::new(),
            scopes: Vec::new(),
            top_scope: 0,
            time_precision_fs: 1_000_000,
        }
    }

    #[test]
    fn alloc_report_allows_ordinary_signals() {
        let f = flat_with(&[(32, None), (8, Some(1024))]);
        assert!(Simulator::alloc_report_with_caps(&f, 4096 << 20, None).is_ok());
    }

    #[test]
    fn alloc_report_refuses_runaway_width_and_names_it() {
        // A 2^32-bit signal — the classic underflowed `0 to N-1` range.
        let f = flat_with(&[(32, None), (1usize << 32, None)]);
        let err = Simulator::alloc_report_with_caps(&f, 4096 << 20, None)
            .expect_err("runaway width must be refused");
        assert!(err.contains("largest allocators"), "{err}");
    }

    #[test]
    fn alloc_report_counts_value_headers_on_narrow_mems() {
        // 2^32 one-bit words cost ~96 GiB of Value headers alone — the cap
        // must be on bytes, not word count.
        let f = flat_with(&[(1, Some((1usize << 32) - 2))]);
        assert!(Simulator::alloc_report_with_caps(&f, 4096 << 20, None).is_err());
    }

    #[test]
    fn alloc_report_honors_total_cap() {
        let f = flat_with(&[(32, Some(1 << 20))]);
        assert!(Simulator::alloc_report_with_caps(&f, 4096 << 20, Some(1 << 20)).is_err());
    }
}
