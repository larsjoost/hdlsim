//! Subprogram body interpreters: `FnRunner` executes function bodies in
//! expression position (pure — `&Simulator`, syscalls dropped except the
//! `&self`-capable class constructs), `ProcRunner` runs procedure bodies
//! with full side effects (`&mut Simulator`). Both share the local-slot
//! write path (`assign_local_slot`).
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::local_slot::{assign_local_slot, target_root, uplevel_mirror};
use super::nba_merge::NbaTxn;
use super::value_util::{eq_strict, lhs_sig, truthy};
use super::{Control, Ev, Simulator};
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::value::Value;
use hdl_ir::{Expr, SigId, Stmt};

/// Loop control raised inside a function body by `exit`/`next` (IR
/// `Break`/`Continue`): pending until the innermost enclosing loop consumes
/// it, propagated outward through nested statements otherwise.
#[derive(Clone, Copy)]
pub(super) enum LoopCtl {
    Break(u32),
    Continue(u32),
}

/// Helper: run function bodies (recursive, no delays) with a local slot space.
/// Pure: syscalls other than class-field/randomize and real-signal assignment
/// are dropped — statement-position subprogram calls use `ProcRunner` instead.
pub(super) struct FnRunner<'a> {
    pub(super) sim: &'a Simulator,
    pub(super) locals: &'a mut Vec<Value>,
    /// Set when a `return` executed — stops the rest of the function body.
    pub(super) returned: bool,
    /// Set when an `exit`/`next` executed — consumed by the innermost
    /// enclosing loop in this body, propagated outward otherwise.
    pub(super) loop_ctl: Option<LoopCtl>,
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
                    if self.returned || self.loop_ctl.is_some() {
                        return;
                    }
                }
            }
            Stmt::If { cond, then, els } => self.exec_if(cond, then, els.as_deref()),
            Stmt::Assign { lhs, rhs, .. } => {
                let v = self.sim.eval_expr(rhs, Some(self.locals));
                // An uplevel shadow write stays in the frame cell here:
                // `FnRunner` holds `&Simulator` (function bodies execute
                // without flat-state mutation — the kernel's purity model),
                // so the flat mirror is unavailable; procedures mirror at
                // their write sites.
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
            Stmt::Break { depth } => self.loop_ctl = Some(LoopCtl::Break((*depth).max(1))),
            Stmt::Continue { depth } => self.loop_ctl = Some(LoopCtl::Continue((*depth).max(1))),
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
                if let Some(hit) = self.sim.case_range_match(c, &v, Some(self.locals)) {
                    if hit {
                        self.exec(body);
                        return;
                    }
                    continue;
                }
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
            // `exit`/`next` from the body: depth 1 is consumed here (break
            // ends the loop, continue falls through to the step), deeper
            // depths propagate to the enclosing loop.
            match self.loop_ctl.take() {
                Some(LoopCtl::Break(d)) if d > 1 => {
                    self.loop_ctl = Some(LoopCtl::Break(d - 1));
                    return;
                }
                Some(LoopCtl::Break(_)) => break,
                Some(LoopCtl::Continue(d)) if d > 1 => {
                    self.loop_ctl = Some(LoopCtl::Continue(d - 1));
                    return;
                }
                Some(LoopCtl::Continue(_)) => {}
                None => {}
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
                let fname = self
                    .sim
                    .cur_fn
                    .get()
                    .map(|fi| self.sim.flat.functions[fi].name.clone())
                    .unwrap_or_default();
                self.sim.note_loop_guard(&fname);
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
            Stmt::AssignDelayed {
                lhs,
                rhs,
                delay,
                transport,
            } => self.exec_assign_delayed(lhs, rhs, delay, *transport),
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
                if let Some(hit) = self.sim.case_range_match(c, &v, Some(self.locals)) {
                    if hit {
                        return self.exec(body);
                    }
                    continue;
                }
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
    fn exec_assign_delayed(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        delay: &Expr,
        transport: bool,
    ) -> Control {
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
            let new_time = self.sim.time + t;
            let reject = if transport { 0 } else { t };
            self.sim
                .delete_pending_nba(sig, new_time, reject, self.sim.cur_proc);
            let fv = self.sim.sig_fit_width(v, w, sig as usize);
            self.sim
                .push_time_event(new_time, Ev::Nba(sig, fv, self.sim.cur_proc));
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
                let fname = (self.sim.cur_fn.get())
                    .map(|fi| self.sim.flat.functions[fi].name.clone())
                    .unwrap_or_default();
                self.sim.note_loop_guard(&fname);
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
                // An uplevel shadow targets an enclosing scope's object (see
                // `FuncIr::uplevel`): same rule as the locals-stack path —
                // the NBA schedules on the flat object (cell untouched),
                // the variable write mirrors the cell immediately.
                let mirror = uplevel_mirror(self.sim, *s);
                if nba {
                    if let Some(real) = mirror {
                        self.sim.stmt_assign_nba(&Expr::Sig(real), rhs, v);
                        return;
                    }
                }
                assign_local_slot(self.sim, self.locals, lhs, v.clone());
                if let Some(real) = mirror {
                    self.sim.assign_to(&Expr::Sig(real), v, None);
                }
                return;
            }
        }
        if nba {
            if let Some(sig) = lhs_sig(lhs) {
                let w = self.sim.flat.signals[sig as usize].width;
                let v = self.sim.convert_for_target(lhs, rhs, v, Some(self.locals));
                self.sim.nba.push(NbaTxn::Nba(
                    sig,
                    self.sim.sig_fit_width(v, w, sig as usize),
                    self.sim.cur_proc,
                ));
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
