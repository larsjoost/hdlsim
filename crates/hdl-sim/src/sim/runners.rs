//! Subprogram body interpreters: `FnRunner` executes function bodies in
//! expression position (pure — `&Simulator`, syscalls dropped except the
//! `&self`-capable class constructs), `ProcRunner` runs procedure bodies
//! with full side effects (`&mut Simulator`). Both share the local-slot
//! write path (`assign_local_slot`).
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::value_util::{eq_strict, fit_width, lhs_sig, truthy};
use super::{Control, Ev, Simulator};
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::value::{Value, VX};
use hdl_ir::{Expr, SigId, Stmt};

/// Helper: run function bodies (recursive, no delays) with a local slot space.
/// Pure: syscalls other than class-field/randomize and real-signal assignment
/// are dropped — statement-position subprogram calls use `ProcRunner` instead.
pub(super) struct FnRunner<'a> {
    pub(super) sim: &'a Simulator,
    pub(super) locals: &'a mut Vec<Value>,
    /// Set when a `return` executed — stops the rest of the function body.
    pub(super) returned: bool,
}

impl<'a> FnRunner<'a> {
    pub(super) fn exec(&mut self, stmt: &Stmt) {
        if self.budget_step() {
            // Abort the function: the enclosing run_proc/run_func
            // unwinds, and the pump-level check reports the interrupt
            // with the live function chain.
            self.returned = true;
            return;
        }
        match stmt {
            Stmt::Spanned { inner, span, .. } => {
                // Report/assert latching wants the statement's own span
                // (the &Simulator runner cannot set the kernel's current
                // span) — pre-decode it here and pass it through.
                if let Stmt::SysCall { name, args, .. } = &**inner {
                    if self.exec_spanned_syscall(name, args, Some(*span)) {
                        return;
                    }
                }
                self.exec(inner)
            }
            Stmt::Return(e) => self.exec_return(e),
            Stmt::Block(ss) => {
                for s in ss {
                    self.exec(s);
                    if self.returned {
                        return;
                    }
                }
            }
            Stmt::If { cond, then, els } => self.exec_if(cond, then, els.as_deref()),
            Stmt::Assign { lhs, rhs, .. } => {
                let v = self.sim.eval_expr(rhs, Some(self.locals));
                assign_local_slot(self.sim, self.locals, lhs, v);
            }
            Stmt::Case {
                expr,
                items,
                default,
                matching,
            } => self.exec_case(expr, items, default.as_deref(), *matching),
            Stmt::ExprStmt(e) => {
                self.sim.eval_expr(e, Some(self.locals));
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => self.exec_for(init, cond, step, body),
            // Statement-position syscalls that can run inside a function
            // body dispatch through `sim/fn_syscall.rs` (see there for the
            // handled set); everything else drops, as before.
            Stmt::SysCall { name, args, .. } if self.exec_syscall(name, args) => {}
            _ => {}
        }
    }

    /// Per-activation statement budget/heartbeat: a loop inside a
    /// function body runs entirely inside FnRunner — without this
    /// counter nothing bounds it or reports progress (the For-loop
    /// guards only check the stop flag, and a loop whose body makes
    /// no calls never touches the call budgets either). True when the
    /// walk must abort (external interrupt).
    fn budget_step(&mut self) -> bool {
        let steps = self.sim.fn_steps.get() + 1;
        self.sim.fn_steps.set(steps);
        if steps % 4096 == 0 {
            self.sim.maybe_heartbeat();
            if self.sim.stop_requested() {
                return true;
            }
        }
        false
    }

    /// Function-body `if`: pure condition eval, no suspension possible.
    fn exec_if(&mut self, cond: &Expr, then: &Stmt, els: Option<&Stmt>) {
        let c = self.sim.eval_expr(cond, Some(self.locals));
        if truthy(&c) {
            self.exec(then);
        } else if let Some(e) = els {
            self.exec(e);
        }
    }

    fn exec_return(&mut self, e: &Expr) {
        let v = self.sim.eval_expr(e, Some(self.locals));
        // The return value keeps its own width, exactly like const-eval
        // (`slots[0] = v`, no resize): the slot width is only a lower
        // bound. Padding up to the declared slot (the 32-slot fallback for
        // an unconstrained vector return) made a 12-bit result read as 32
        // in the caller — both `'length` of the bound formal and the bits
        // beyond the real value — feeding `data(0 to data'length - 1)`
        // writes outside the target field.
        self.locals[0] = v;
        self.returned = true;
    }

    fn exec_case(
        &mut self,
        expr: &Expr,
        items: &[(Vec<Expr>, Stmt)],
        default: Option<&Stmt>,
        matching: bool,
    ) {
        let v = self.sim.eval_expr(expr, Some(self.locals));
        for (conds, body) in items {
            for c in conds {
                let cv = self.sim.eval_expr(c, Some(self.locals));
                let hit = if matching {
                    v.matches_case(&cv)
                } else {
                    eq_strict(&v, &cv)
                };
                if hit {
                    self.exec(body);
                    return;
                }
            }
        }
        if let Some(d) = default {
            self.exec(d);
        }
    }

    fn exec_for(&mut self, init: &Stmt, cond: &Expr, step: &Stmt, body: &Stmt) {
        self.exec(init);
        let mut guard = 0u32;
        loop {
            let c = self.sim.eval_expr(cond, Some(self.locals));
            if !truthy(&c) {
                break;
            }
            self.exec(body);
            if self.returned {
                return;
            }
            self.exec(step);
            guard += 1;
            if guard % 1024 == 0 {
                self.sim.maybe_heartbeat();
                if self.sim.stop_requested() {
                    break;
                }
            }
            if guard > 1_000_000 {
                break;
            }
        }
    }
}

/// Helper: run procedure bodies (statement-position subprogram calls) with
/// full side effects. `FnRunner` holds `&Simulator`, so syscalls and signal
/// assignment would be dropped; this runner holds `&mut Simulator`.
/// `wait`/`#delay` inside a procedure still cannot suspend the caller (the
/// body runs inline within one `sys_call`), so those warn and continue.
pub(super) struct ProcRunner<'a> {
    pub(super) sim: &'a mut Simulator,
    pub(super) locals: &'a mut Vec<Value>,
    /// Set when a `return` executed — stops the rest of the body.
    pub(super) returned: bool,
}

impl<'a> ProcRunner<'a> {
    pub(super) fn exec(&mut self, stmt: &Stmt) -> Control {
        match stmt {
            Stmt::Spanned { inner, .. } => self.exec(inner),
            Stmt::Return(e) => self.exec_return(e),
            Stmt::Block(ss) => self.exec_block(ss),
            Stmt::If { cond, then, els } => self.exec_if(cond, then, els.as_deref()),
            Stmt::Assign { lhs, rhs, nba } => {
                let v = self.sim.eval_assign_rhs(lhs, rhs, Some(self.locals));
                self.assign(lhs, rhs, v, *nba);
                Control::Done
            }
            Stmt::Case {
                expr,
                items,
                default,
                matching,
            } => self.exec_case(expr, items, default.as_deref(), *matching),
            Stmt::ExprStmt(e) => {
                self.sim.eval_expr(e, Some(self.locals));
                Control::Done
            }
            Stmt::SysCall { name, args, shapes } => {
                self.sim
                    .sys_call(name, args, shapes, Some(&mut *self.locals));
                Control::Done
            }
            Stmt::Break { depth } => Control::Break((*depth).max(1)),
            Stmt::Continue { depth } => Control::Continue((*depth).max(1)),
            Stmt::ProcContAssign { lhs, rhs } => self.exec_proc_cont_assign(lhs, rhs),
            Stmt::Deassign { lhs } => self.exec_proc_deassign(lhs),
            Stmt::AssignDelayed { lhs, rhs, delay } => self.exec_assign_delayed(lhs, rhs, delay),
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => self.exec_for(init, cond, step, body),
            Stmt::Repeat { count, body } => self.exec_repeat(count, body),
            Stmt::Delay { .. } | Stmt::Wait { .. } | Stmt::WaitUntil { .. } => {
                self.exec_suspend_unsupported()
            }
            Stmt::Null => Control::Done,
        }
    }

    fn exec_return(&mut self, e: &Expr) -> Control {
        let v = self.sim.eval_expr(e, Some(self.locals));
        // Same lower-bound rule as `FnRunner`'s return: the value keeps
        // its own width, no resize.
        self.locals[0] = v;
        self.returned = true;
        Control::Done
    }

    fn exec_block(&mut self, ss: &[Stmt]) -> Control {
        for s in ss {
            match self.exec(s) {
                Control::Done => {
                    if self.returned {
                        return Control::Done;
                    }
                }
                other => return other,
            }
        }
        Control::Done
    }

    fn exec_if(&mut self, cond: &Expr, then: &Stmt, els: Option<&Stmt>) -> Control {
        let c = self.sim.eval_expr(cond, Some(self.locals));
        if truthy(&c) {
            self.exec(then)
        } else if let Some(e) = els {
            self.exec(e)
        } else {
            Control::Done
        }
    }

    fn exec_case(
        &mut self,
        expr: &Expr,
        items: &[(Vec<Expr>, Stmt)],
        default: Option<&Stmt>,
        matching: bool,
    ) -> Control {
        let v = self.sim.eval_expr(expr, Some(self.locals));
        for (conds, body) in items {
            for c in conds {
                let cv = self.sim.eval_expr(c, Some(self.locals));
                let hit = if matching {
                    v.matches_case(&cv)
                } else {
                    eq_strict(&v, &cv)
                };
                if hit {
                    return self.exec(body);
                }
            }
        }
        if let Some(d) = default {
            return self.exec(d);
        }
        Control::Done
    }

    /// Non-blocking / delayed assignment inside a procedure body: zero-delay
    /// delayed assigns collapse into the NBA region, longer delays schedule
    /// an `Ev::Nba`/`Ev::NbaExpr` at `now + t`.
    fn exec_assign_delayed(&mut self, lhs: &Expr, rhs: &Expr, delay: &Expr) -> Control {
        let v = self.sim.eval_assign_rhs(lhs, rhs, Some(self.locals));
        let t = self
            .sim
            .eval_expr(delay, Some(self.locals))
            .to_u64()
            .unwrap_or(0);
        if t == 0 {
            self.assign(lhs, rhs, v, true);
        } else if let Some(sig) = lhs_sig(lhs) {
            let w = self.sim.flat.signals[sig as usize].width;
            let v = self.sim.convert_for_target(lhs, rhs, v, Some(self.locals));
            self.sim.push_time_event(
                self.sim.time + t,
                Ev::Nba(sig, fit_width(v, w), self.sim.cur_proc),
            );
        } else {
            let lhs = self.sim.concretize_target(lhs);
            self.sim
                .push_time_event(self.sim.time + t, Ev::NbaExpr(lhs, v, self.sim.cur_proc));
        }
        Control::Done
    }

    fn exec_for(&mut self, init: &Stmt, cond: &Expr, step: &Stmt, body: &Stmt) -> Control {
        self.exec(init);
        let mut guard = 0u32;
        loop {
            let c = self.sim.eval_expr(cond, Some(self.locals));
            if !truthy(&c) {
                break;
            }
            match self.exec(body) {
                Control::Break(d) if d > 1 => return Control::Break(d - 1),
                Control::Break(_) => break,
                Control::Continue(d) if d > 1 => return Control::Continue(d - 1),
                Control::Continue(_) => {}
                Control::Done if self.returned => {
                    return Control::Done;
                }
                _ => {}
            }
            self.exec(step);
            guard += 1;
            if guard % 1024 == 0 {
                self.sim.maybe_heartbeat();
                if self.sim.stop_requested() {
                    break;
                }
            }
            if guard > 1_000_000 {
                break;
            }
        }
        Control::Done
    }

    fn exec_repeat(&mut self, count: &Expr, body: &Stmt) -> Control {
        let n = self
            .sim
            .eval_expr(count, Some(self.locals))
            .to_u64()
            .unwrap_or(0);
        for _ in 0..n {
            match self.exec(body) {
                Control::Break(d) if d > 1 => return Control::Break(d - 1),
                Control::Break(_) => break,
                Control::Continue(d) if d > 1 => return Control::Continue(d - 1),
                Control::Done | Control::Continue(_) if self.returned => {
                    return Control::Done;
                }
                _ => {}
            }
        }
        Control::Done
    }

    /// The body runs inline inside one `sys_call`, so a suspend cannot
    /// return to the caller with its position saved. Warn instead of
    /// silently ignoring the statement.
    fn exec_suspend_unsupported(&mut self) -> Control {
        self.sim.emit(SimEvent::Message {
            scope: self.sim.cur_scope(),
            text: format!(
                "warning: wait/delay inside a procedure is not supported; continuing without suspending at t={}\n",
                self.sim.time
            ),
            time_fs: self.sim.time,
            span: self.sim.cur_span,
            severity: Some(MessageSeverity::Warning),
        });
        Control::Done
    }

    /// Procedural continuous assignment in a procedure body: register it only
    /// when its expressions do not reference the procedure's frame slots —
    /// those die with the call, and the fixpoint would read wrong values
    /// afterwards. The one-shot write happens either way.
    fn exec_proc_cont_assign(&mut self, lhs: &Expr, rhs: &Expr) -> Control {
        let v = self.sim.eval_expr(rhs, Some(self.locals));
        let v = self.sim.convert_for_target(lhs, rhs, v, Some(self.locals));
        self.sim.assign_to(lhs, v, Some(self.locals));
        let mut reads: Vec<SigId> = Vec::new();
        lhs.collect_sigs(&mut reads);
        rhs.collect_sigs(&mut reads);
        let uses_locals = reads.iter().any(|s| (*s as usize) < self.locals.len());
        match lhs_sig(lhs) {
            Some(sig) if !uses_locals => {
                self.sim
                    .register_pca(sig, lhs, rhs, self.locals.len());
            }
            _ => self.sim.emit(SimEvent::Message {
                scope: self.sim.cur_scope(),
                text: format!(
                    "warning: procedural continuous assignment inside a procedure is only driven while it references module signals at t={}\n",
                    self.sim.time
                ),
                time_fs: self.sim.time,
                span: self.sim.cur_span,
                severity: Some(MessageSeverity::Warning),
            }),
        }
        Control::Done
    }

    /// `deassign` inside a procedure body: drop the target's registration.
    fn exec_proc_deassign(&mut self, lhs: &Expr) -> Control {
        if let Some(sig) = lhs_sig(lhs) {
            self.sim.remove_pca(sig);
        }
        Control::Done
    }

    /// Assign `v` to `lhs` in a procedure body: frame-slot writes for
    /// variables (direct, indexed, or sliced), real-signal writes for
    /// signals — blocking or NBA, mirroring the process executor.
    fn assign(&mut self, lhs: &Expr, rhs: &Expr, v: Value, nba: bool) {
        let base = match lhs {
            Expr::Sig(_) => Some(lhs),
            Expr::Idx { e, .. } | Expr::Sel { e, .. } => target_root(e),
            _ => None,
        };
        if let Some(Expr::Sig(s)) = base {
            if (*s as usize) < self.locals.len() {
                assign_local_slot(self.sim, self.locals, lhs, v);
                return;
            }
        }
        if nba {
            if let Some(sig) = lhs_sig(lhs) {
                let w = self.sim.flat.signals[sig as usize].width;
                let v = self.sim.convert_for_target(lhs, rhs, v, Some(self.locals));
                self.sim.nba.push((sig, fit_width(v, w), self.sim.cur_proc));
            } else {
                let lhs = self.sim.concretize_target(lhs);
                self.sim.nba_apply_later(lhs, v);
            }
        } else {
            let v = self.sim.convert_for_target(lhs, rhs, v, Some(self.locals));
            self.sim.assign_to(lhs, v, Some(self.locals));
        }
    }
}

/// Write a local slot: direct, indexed (`v(i) := x`), or sliced
/// (`v(hi downto lo) := x`), shared by `FnRunner` and `ProcRunner`.
fn assign_local_slot(sim: &Simulator, locals: &mut Vec<Value>, lhs: &Expr, v: Value) {
    match lhs {
        Expr::Sig(s) => {
            let i = *s as usize;
            if i < locals.len() {
                let w = locals[i].width().max(1);
                // Equal width needs no repack — move the value instead of
                // resize's copy.
                locals[i] = if v.width() == w { v } else { v.resize(w) };
            }
        }
        // `v(i) := x` / `v(hi downto lo) := x` on a local slot:
        // splice the rhs bits in at the offset, growing with X.
        Expr::Idx { e, i } if matches!(&**e, Expr::Sig(_)) => {
            if let Expr::Sig(s) = &**e {
                let idx = sim.eval_expr(i, Some(locals));
                if let Some(a) = idx.to_u64() {
                    let s = *s as usize;
                    if s < locals.len() {
                        slot_splice(sim, locals, s, a as usize, v.width().max(1), &v);
                    }
                }
            }
        }
        Expr::Sel { e, msb, lsb } if matches!(&**e, Expr::Sig(_)) => {
            if let Expr::Sig(s) = &**e {
                let m = sim.eval_expr(msb, Some(locals));
                let l = sim.eval_expr(lsb, Some(locals));
                if let (Some(m), Some(l)) = (m.to_u64(), l.to_u64()) {
                    let s = *s as usize;
                    let (m, l) = (m as usize, l as usize);
                    // A null range (m < l) selects no elements: the
                    // write is a no-op, not a 1-bit splice at a
                    // wrapped offset.
                    if s < locals.len() && m >= l {
                        slot_splice(sim, locals, s, l, m - l + 1, &v);
                    }
                }
            }
        }
        // Nested base (`rec.field(k) := x` on a record local): unwind
        // the chain to the root slot and an absolute bit offset.
        Expr::Idx { .. } | Expr::Sel { .. } => {
            let Some((slot, off, w)) = local_slot_target(sim, locals, lhs, v.width().max(1)) else {
                return;
            };
            slot_splice(sim, locals, slot, off, w, &v);
        }
        _ => {}
    }
}

/// (root slot, absolute low bit, width) of a write target over a local
/// slot: a nested slice's bounds index its base span's value (bit 0 = the
/// span's LSB end), so each level shifts by the base span's low bound; an
/// element write keeps the value's width (`def_w`).
fn local_slot_target(
    sim: &Simulator,
    locals: &Vec<Value>,
    lhs: &Expr,
    def_w: usize,
) -> Option<(usize, usize, usize)> {
    match lhs {
        Expr::Sig(s) => {
            let s = *s as usize;
            (s < locals.len()).then_some((s, 0, 1))
        }
        Expr::Idx { e, i } => {
            let (slot, off, _) = local_slot_target(sim, locals, e, 1)?;
            let a = sim.eval_expr(i, Some(locals)).to_u64()? as usize;
            Some((slot, off + a, def_w))
        }
        Expr::Sel { e, msb, lsb } => {
            let (slot, off, _) = local_slot_target(sim, locals, e, 1)?;
            let mv = sim.eval_expr(msb, Some(locals));
            let lv = sim.eval_expr(lsb, Some(locals));
            let m = mv.to_u64()? as usize;
            let l = lv.to_u64()? as usize;
            // A null range (m < l) selects no elements: no write.
            if m < l {
                return None;
            }
            Some((slot, off + l, m - l + 1))
        }
        _ => None,
    }
}

/// Innermost base of an indexed/sliced target chain: the storage the
/// chain actually addresses.
fn target_root(lhs: &Expr) -> Option<&Expr> {
    match lhs {
        Expr::Sig(_) => Some(lhs),
        Expr::Idx { e, .. } | Expr::Sel { e, .. } => target_root(e),
        _ => None,
    }
}

/// Splice `v` into local slot `s` at bit offset `off`, growing the slot
/// with X — the shared body of the indexed and sliced local writes.
fn slot_splice(sim: &Simulator, locals: &mut [Value], s: usize, off: usize, w: usize, v: &Value) {
    if off + w > (1 << 20) {
        // A splice this far outside the slot can only come from a
        // wrapped/garbage offset: growing the slot to `off + w` would
        // try to allocate a multi-gigabit value inside a single
        // evaluation, hanging the kernel with no guard to trip. Drop
        // the write and latch a report — a silent drop would corrupt
        // the design without a trace, and `&Simulator` cannot emit.
        let fndesc = sim
            .fn_stack
            .borrow()
            .last()
            .and_then(|i| sim.flat.functions.get(*i))
            .map(|f| format!(" in function '{}'", f.name))
            .unwrap_or_default();
        sim.slot_spill
            .borrow_mut()
            .get_or_insert(format!("slot {} bit offset {} (+{}){}", s, off, w, fndesc));
        return;
    }
    if locals[s].bits().len() < off + w {
        let mut bits = locals[s].bits().to_vec();
        bits.resize(off + w, VX);
        locals[s] = Value::from_bits(bits);
    }
    for b in 0..w {
        locals[s].set_bit(off + b, v.bit(b));
    }
}
