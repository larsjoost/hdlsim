//! Subprogram execution: function bodies in expression position
//! (`run_func` via `FnRunner`), user procedures in statement position
//! (`run_procedure` via `ProcRunner`), frame construction (argument
//! binding, interface defaults, hidden shape slots, dynamic-width
//! locals), the runaway-call budget, and SV class field access.
//! Overload resolution lives in `sim/func_match.rs`.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use hdl_ir::elab::FlatFunc;
use hdl_ir::value::{Value, VX};
use hdl_ir::{Expr, FormalShape, ShapeBind, SigId};

use super::runners::{FnRunner, ProcRunner};
use super::Simulator;

/// Whether formal `i` of `f` is an array-of-real: its `arg_real_ranges`
/// tile the slot in contiguous 64-bit spans from bit 0 (every word an
/// f64). A bound actual of such a formal must enter the frame
/// real-marked — element reads `f(i)` lower to dynamic-bounds slices
/// that `sel_real_len` cannot fold, so the value-level rule in `eval_sel`
/// (`v.real && width == 64`) is what re-marks each element slice, and
/// whole-array copies into locals propagate the marker through
/// `resize`. A mixed record (only some fields real) must not be marked:
/// the marker would mislabel its non-real 64-bit slices.
fn formal_is_real_blob(f: &FlatFunc, i: usize) -> bool {
    let Some(rs) = f.arg_real_ranges.get(i) else {
        return false;
    };
    if rs.is_empty() {
        return false;
    }
    let mut sorted: Vec<(u32, u32)> = rs.clone();
    sorted.sort_unstable();
    let mut next = 0u32;
    sorted.iter().all(|&(lo, hi)| {
        let ok = lo == next && hi >= lo && hi - lo + 1 == 64;
        next = hi + 1;
        ok
    })
}

impl Simulator {
    /// Execute function `fi` with the given argument expressions; returns
    /// slot 0 (the function-name slot, i.e. the return value). Shared by
    /// plain calls and class method calls.
    /// Dynamic-width locals (`variable s : string(1 to size)`): the
    /// registered slot width is a fallback because the constraint reads
    /// formals with no values yet. Re-fold the recorded bit-width
    /// expression with the actuals bound — the runtime twin of
    /// `const_eval_func`'s per-call re-fold. Unfoldable (X actual) or
    /// oversized: keep the fallback, the body folds to X on use.
    fn fold_dyn_locals(&self, dyn_locals: &[(SigId, Expr)], lvals: &mut Vec<Value>) {
        for (slot, wexpr) in dyn_locals {
            let i = *slot as usize;
            if i >= lvals.len() {
                continue;
            }
            let wv = self.eval_expr(wexpr, Some(lvals));
            if let Some(w) = wv.to_u64().filter(|w| *w <= 1 << 24) {
                lvals[i] = Value::x(w.max(1) as usize);
            }
        }
    }

    /// Fill a callee frame's hidden shape slots from the call's binds. The
    /// bound lo/asc evaluate in the caller's context; a shape-bound formal
    /// with no bind (the call site was lowered against an interface-only
    /// stub) takes the formal's recorded fallback. Hidden slots sit between
    /// the formals and the locals, so each lands at its own SigId index.
    fn fill_hidden(
        hidden: &[FormalShape],
        shapes: &[ShapeBind],
        lvals: &mut Vec<Value>,
        mut eval: impl FnMut(&Expr) -> Value,
    ) {
        // Reserve and set one hidden slot, growing the frame with X.
        fn put(lvals: &mut Vec<Value>, id: usize, v: Value) {
            while lvals.len() <= id {
                lvals.push(Value::x(32));
            }
            lvals[id] = v.resize(32);
        }
        for h in hidden {
            let bind = shapes.iter().find(|b| b.formal == h.formal);
            let (lo, asc) = match bind {
                Some(b) => {
                    let lo_v = eval(&b.lo);
                    let asc_v = eval(&b.asc);
                    (lo_v, asc_v)
                }
                None => (
                    Value::from_u64(32, h.fb_lo.max(0) as u64),
                    Value::from_u64(32, h.fb_asc as u64),
                ),
            };
            put(lvals, h.lo as usize, lo);
            put(lvals, h.asc as usize, asc);
            // Per-dimension (low, size) slots for the multi-dimensional
            // fold: the bind's caller-context dims — static literals, or
            // runtime dim-shape reads on a shape-unknown (unconstrained /
            // generic-constrained port) actual whose flat dim table
            // answers. A count of 0 means even the runtime read could not
            // answer (the actual has no dim record): fall back to the
            // formal's recorded convention, one element per dimension.
            for (d, &(lod, nd)) in h.dims.iter().enumerate() {
                let (lo, n) = match bind.and_then(|b| b.dims.get(d)) {
                    Some((lo, n)) => {
                        let (lo, n) = (eval(lo), eval(n));
                        match n.to_u64() {
                            Some(0) | None => (
                                Value::from_u64(32, h.fb_lo.max(0) as u64),
                                Value::from_u64(32, 1),
                            ),
                            Some(_) => (lo, n),
                        }
                    }
                    None => (
                        Value::from_u64(32, h.fb_lo.max(0) as u64),
                        Value::from_u64(32, 1),
                    ),
                };
                put(lvals, lod as usize, lo);
                put(lvals, nd as usize, n);
            }
        }
    }

    /// Count one runtime subprogram call against the runaway-call budget
    /// (not const-eval/elaboration, which run with `cur_proc = None`). A
    /// loop whose body only calls functions never returns to
    /// `exec_frames`, so the interpreter-step budget there cannot see it —
    /// see `report_fn_runaway`. Continuous assigns evaluate under the
    /// fixpoint's `u32::MAX` sentinel; those calls are attributed to the
    /// fixpoint itself. Shared by `run_func` and `run_procedure`.
    fn count_runaway_call(&self, fname: &str) {
        let Some(pid) = self.cur_proc else {
            return;
        };
        let calls = self.fn_calls.get() + 1;
        self.fn_calls.set(calls);
        if calls > self.max_fn_calls && self.fn_runaway.borrow().is_none() {
            let origin = if pid == u32::MAX {
                "<continuous-assign fixpoint>".to_string()
            } else {
                self.flat.procs[pid as usize].origin.clone()
            };
            self.fn_runaway
                .borrow_mut()
                .get_or_insert((origin, fname.to_string()));
            self.fn_runaway_hit.set(true);
            self.capture_fn_chain();
        }
    }

    pub(super) fn run_func(
        &self,
        fi: usize,
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&Vec<Value>>,
    ) -> Value {
        let f = &self.flat.functions[fi];
        // A bodiless stub executed for real returns the default value of
        // its return type silently — latch a warning (the pump drains it).
        // The math_real stub family is intercepted before this point and
        // evaluated natively, so only genuinely bodiless calls latch.
        if hdl_ir::is_bodiless(&f.body) {
            self.note_no_body_call(&f.name);
        }
        // Runaway-loop budget: count every call made at runtime (not
        // const-eval/elaboration, which run with cur_proc = None). A loop
        // whose body only calls functions never returns to `exec_frames`,
        // so the interpreter-step budget there cannot see it — see
        // `report_fn_runaway`. Continuous assigns evaluate under the
        // fixpoint's u32::MAX sentinel; those calls are attributed to the
        // fixpoint itself.
        self.count_runaway_call(&f.name);
        // Latched: unwind with X so the enclosing evaluation (fixpoint
        // sweep, process statement) reaches a latch check promptly instead
        // of grinding through the runaway computation.
        if self.fn_runaway_hit.get() {
            return Value::x(f.ret_width.max(1));
        }
        // Recursion guard: a self-recursive function (or a cycle of
        // mutually recursive overloads) would otherwise overflow the
        // stack. Latch the name and unwind with X; the pump reports the
        // latch and stops the run.
        let d = self.fn_depth.get() + 1;
        if d > self.max_func_depth {
            self.fn_recursion.borrow_mut().get_or_insert(f.name.clone());
            self.capture_fn_chain();
            return Value::x(f.ret_width.max(1));
        }
        self.fn_depth.set(d);
        self.fn_stack.borrow_mut().push(fi);
        if d == 1 {
            self.cur_root_fn.set(Some(fi));
        }
        self.trace_fn_root(&f.name, d);
        let mut lvals = self.func_frame(fi, args, shapes, locals);
        // Functions with delays are not supported — execute recursively.
        let saved_fn = self.cur_fn.replace(Some(fi));
        // The body is `flat`-owned (executed by reference): memoizable.
        let saved_memo = self.expr_memo.replace(true);
        let mut runner = FnRunner {
            sim: self,
            locals: &mut lvals,
            returned: false,
            loop_ctl: None,
        };
        runner.exec(&f.body);
        self.expr_memo.set(saved_memo);
        let mut r = lvals[0].clone();
        // The return value crosses the frame boundary as raw bits: a real
        // return type (scalar or array-of-real — the latter registered on
        // slot 0 by `ret_slot_real_ranges`) must re-enter the caller with
        // the real marker, or the caller's assign int→real-converts the
        // f64 bit pattern.
        if f.ret_ty == "real" || f.local_real_ranges.iter().any(|(id, _)| *id == 0) {
            r.real = true;
        }
        self.cur_fn.set(saved_fn);
        self.fn_depth.set(d - 1);
        self.fn_stack.borrow_mut().pop();
        r
    }

    /// Build a callee frame: slot 0 is the return slot, then the bound
    /// actuals (never truncated below their width), interface defaults for
    /// omitted trailing formals, hidden shape slots, and the re-folded
    /// dynamic-width locals.
    fn func_frame(
        &self,
        fi: usize,
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&Vec<Value>>,
    ) -> Vec<Value> {
        let f = &self.flat.functions[fi];
        let mut lvals: Vec<Value> = Vec::with_capacity(f.slots.len());
        lvals.push(Value::x(f.ret_width)); // slot 0 = function name (return value)
        for (i, a) in args.iter().enumerate() {
            let w = f.slots.get(i + 1).copied().unwrap_or(1);
            let v = self.eval_expr(a, locals);
            // The frame image is canonical: the same layout a whole-signal
            // read produces, element 'left at the MSB end. Every frame
            // addressing form decodes that layout — dynamic windows, static
            // windows, multi-dim element folds, the whole-slot copy — so a
            // mem-backed whole-signal actual moves in without element-order
            // conversion, and RETURN hands slot 0 back unchanged.
            // Same rule as `run_procedure`: an actual wider than the declared
            // slot (unconstrained array-of-record formals) keeps its full
            // width — the slot is a lower bound, never a truncation. A
            // null-range actual (`""`) keeps its zero width: padding it to
            // the slot width would report `'length = 1` and defeat
            // null-range guards (`if number'length = 0`).
            // A shape-bound (unconstrained) formal also never pads UP: the
            // formal's subtype is inferred from the actual, so `'length`
            // must report the actual's width — padding it to the declared
            // slot width (32 for unconstrained formals) made a 12-bit
            // actual read as 32 and sent `data(0 to data'length - 1)`
            // writes outside the target field.
            let mut pv = if v.width() == 0 || f.hidden.iter().any(|h| h.formal == i) {
                v
            } else {
                v.resize(w.max(v.width()))
            };
            // A `real` formal's actual is an f64 bit pattern: mark it real
            // so the body's arithmetic reads the number, not the pattern as
            // an integer (Value::slice clears the marker and frame slots
            // carry no type registry — only `formal_types` identifies it).
            if f.formal_types.get(i).map(|t| t == "real").unwrap_or(false) && pv.width() == 64 {
                pv.real = true;
            }
            // An array-of-real formal's whole bound value is a real blob:
            // mark it so element reads through the formal decode f64 (see
            // `formal_is_real_blob`).
            if formal_is_real_blob(f, i) {
                pv.real = true;
            }
            lvals.push(pv);
        }
        // Omitted trailing actuals take the formals' recorded interface
        // defaults (`w : natural := 8`); anything after the formals (locals)
        // starts X as before.
        while lvals.len() < (f.arity + 1).min(f.slots.len()) {
            let j = lvals.len() - 1;
            let w = f.slots.get(j + 1).copied().unwrap_or(1);
            let v = match f.defaults.get(j).and_then(|d| d.as_ref()) {
                Some(d) => d.clone().resize(w),
                None => Value::x(w),
            };
            lvals.push(v);
        }
        Self::fill_hidden(&f.hidden, shapes, &mut lvals, |e| self.eval_expr(e, locals));
        while lvals.len() < f.slots.len() {
            lvals.push(Value::x(f.slots[lvals.len()]));
        }
        self.fold_dyn_locals(&f.dyn_locals, &mut lvals);
        // Seed the uplevel shadows from the flat objects they mirror
        // (`FuncIr::uplevel`): the body's reads must see the enclosing
        // object's current value; writes mirror back at the assignment
        // sites (see `uplevel_mirror`).
        for (sh, real) in f.uplevel.iter().copied() {
            lvals[sh as usize] = self.eval_sig_read(real, None);
        }
        lvals
    }

    /// --trace-calls: log the roots of call trees (depth 0→1) —
    /// identifies which process/assign drives a hot function without
    /// flooding multi-million-call logs. Capped at 300 lines.
    fn trace_fn_root(&self, name: &str, d: usize) {
        if self.trace_calls && d == 1 {
            thread_local! {
                static ROOTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
            }
            let n = ROOTS.with(|c| {
                let n = c.get() + 1;
                c.set(n);
                n
            });
            if n <= 300 {
                let origin = match self.cur_proc {
                    None => "<none>".to_string(),
                    Some(u32::MAX) => "<assign-fixpoint>".to_string(),
                    Some(p) => self.flat.procs[p as usize].origin.clone(),
                };
                eprintln!("fnroot #{n} {} proc={origin} t={}fs", name, self.time);
            }
        }
    }

    /// Run a user procedure called in statement position. Unlike `run_func`
    /// (expression position, pure), the body executes with `&mut self`, so
    /// syscalls (report/assert/finish/textio) and signal assignment take
    /// effect instead of being silently dropped.
    pub(super) fn run_procedure(
        &mut self,
        fi: usize,
        args: &[Expr],
        shapes: &[ShapeBind],
        caller: Option<&mut Vec<Value>>,
    ) {
        // The body executes from the lifetime-stable `fn_bodies` copy (one
        // `Rc` bump per call, no deep clone), so its node addresses are valid
        // memo keys and the stable-tree/expr-memo gates stay as the caller
        // set them — unlike the old per-call `FlatFunc` clone, whose addresses
        // churned and forced them off (see sim/type_flags.rs).
        // Same recursion guard as `run_func` (shared `fn_depth`, so function
        // ↔ procedure call chains count together). Procedure calls from a
        // process count toward the same runaway-call budget.
        let name = self.flat.functions[fi].name.clone();
        let modes = self.flat.functions[fi].modes.clone();
        let classes = self.flat.functions[fi].classes.clone();
        let body = std::sync::Arc::clone(&self.fn_bodies[fi]);
        // A bodiless procedure stub (same trap as `run_func`'s): nothing
        // runs, the call returns silently. Latch a warning.
        if hdl_ir::is_bodiless(&body) {
            self.note_no_body_call(&name);
        }
        let d = self.fn_depth.get() + 1;
        if d > self.max_func_depth {
            self.fn_recursion.borrow_mut().get_or_insert(name);
            return;
        }
        self.count_runaway_call(&name);
        if self.fn_runaway_hit.get() {
            return; // unwind (see run_func)
        }
        self.fn_depth.set(d);
        self.fn_stack.borrow_mut().push(fi);
        let mut lvals = self.proc_frame(fi, args, shapes, caller.as_deref());
        let saved_fn = self.cur_fn.replace(Some(fi));
        let mut runner = ProcRunner {
            sim: self,
            locals: &mut lvals,
            returned: false,
        };
        runner.exec(&body);
        self.cur_fn.set(saved_fn);
        self.fn_depth.set(d - 1);
        self.fn_stack.borrow_mut().pop();
        self.copy_back_formals(&modes, &classes, args, &lvals, caller); // §4.3 inout/out copy-back
    }

    /// Build a procedure callee frame: return slot, bound actuals (never
    /// truncated below their width), hidden shape slots, and re-folded
    /// dynamic-width locals. No interface defaults — procedures bind every
    /// formal explicitly.
    pub(super) fn proc_frame(
        &self,
        fi: usize,
        args: &[Expr],
        shapes: &[ShapeBind],
        caller: Option<&Vec<Value>>,
    ) -> Vec<Value> {
        let f = &self.flat.functions[fi];
        let mut lvals: Vec<Value> = Vec::with_capacity(f.slots.len());
        lvals.push(Value::x(f.ret_width.max(1))); // slot 0 = return slot (unused)
        for (i, a) in args.iter().enumerate() {
            let w = f.slots.get(i + 1).copied().unwrap_or(1);
            let v = self.eval_expr(a, caller);
            // The frame image is canonical (same layout a whole-signal read
            // produces — see `func_frame`): no element-order conversion at
            // the call boundary.
            // An actual wider than the declared slot (unconstrained string
            // parameters) keeps its full width — the slot is a lower bound,
            // never a truncation. A null-range actual keeps its zero width
            // (see run_func: `'length` of the formal must stay 0).
            // Shape-bound (unconstrained) formals never pad up either: the
            // formal's subtype is inferred from the actual (same rule as
            // func_frame).
            let mut pv = if v.width() == 0 || f.hidden.iter().any(|h| h.formal == i) {
                v
            } else {
                v.resize(w.max(v.width()))
            };
            // Same array-of-real blob marking as `func_frame` (see
            // `formal_is_real_blob`).
            if formal_is_real_blob(f, i) {
                pv.real = true;
            } else if f.formal_types.get(i).map(String::as_str) == Some("real") {
                // A scalar-real formal's slot carries the IEEE-754 marker:
                // frame slots have no flat-signal registry, so this marker
                // is the body's only type signal for the formal.
                pv.real = true;
            }
            lvals.push(pv);
        }
        while lvals.len() < f.slots.len() {
            lvals.push(Value::x(f.slots[lvals.len()]));
        }
        Self::fill_hidden(&f.hidden, shapes, &mut lvals, |e| self.eval_expr(e, caller));
        self.fold_dyn_locals(&f.dyn_locals, &mut lvals);
        // Seed the uplevel shadows from the flat objects they mirror
        // (`FuncIr::uplevel`, same rule as `func_frame`).
        for (sh, real) in f.uplevel.iter().copied() {
            lvals[sh as usize] = self.eval_sig_read(real, None);
        }
        lvals
    }

    /// Read field bits `[lsb..lsb+w)` of the object word for `handle` in
    /// class `cn` (null handle → all X).
    pub(super) fn read_field(&self, cn: &str, handle: u64, lsb: usize, w: usize) -> Value {
        if handle == u64::MAX {
            return Value::x(w);
        }
        let objs = self.objs.borrow();
        if let Some(word) = objs.get(cn).and_then(|m| m.get(handle as usize)) {
            let mut bits = vec![VX; w];
            for (j, b) in bits.iter_mut().enumerate() {
                if let Some(&v) = word.bits().get(lsb + j) {
                    *b = v;
                }
            }
            return Value::from_bits(bits);
        }
        Value::x(w)
    }

    /// Write field bits `[lsb..lsb+w)` of the object word for `handle`.
    pub(super) fn write_field(&self, cn: &str, handle: u64, lsb: usize, w: usize, v: &Value) {
        if handle == u64::MAX {
            return;
        }
        let mut objs = self.objs.borrow_mut();
        if let Some(word) = objs.get_mut(cn).and_then(|m| m.get_mut(handle as usize)) {
            let mut bits = word.bits().to_vec();
            while bits.len() < lsb + w {
                bits.push(VX);
            }
            for j in 0..w {
                bits[lsb + j] = v.bits().get(j).copied().unwrap_or(VX);
            }
            *word = Value::from_bits(bits);
        }
    }
}
