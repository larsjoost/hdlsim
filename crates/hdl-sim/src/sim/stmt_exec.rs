//! The statement interpreter: `exec_stmt` dispatches one borrowed arena
//! statement — conditionals and loops push frames, waits park or suspend,
//! assignments evaluate and write (immediately or via the NBA region) —
//! plus the NBA-target concretization that freezes index/bound expressions
//! at assignment time.
//!
//! Statements arrive as references into the statement arena
//! (`sim/stmt_arena.rs`); `meta` carries the arena ids of the statement's
//! child lists, so frame pushes are id pushes and nothing is cloned on the
//! execution path. (When statements were executed by value, branch and
//! loop bodies were deep-cloned per execution/iteration.)
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::nba_merge::NbaTxn;
use super::{fit_width, lhs_sig, truthy, Control, Ev, Frame, Simulator, StmtMeta};
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::fmt_time;
use hdl_ir::value::Value;
use hdl_ir::{Edge, Expr, ShapeBind, Stmt};
use hdl_syntax::source::Span;

impl Simulator {
    pub(super) fn exec_stmt(&mut self, pid: u32, stmt: &Stmt, meta: &StmtMeta) -> Control {
        match stmt {
            Stmt::Spanned { span, inner } => self.exec_spanned(pid, *span, inner, meta),
            Stmt::Null => Control::Done,
            // `return` outside a function body (shouldn't happen) — ignore.
            Stmt::Return(_) => {
                // Inside a procedure body (ProcCall frame on the stack),
                // `return` pops the body frames and the ProcCall marker so
                // execution continues in the caller after the call site.
                let mut proc_call_data: Option<(Vec<hdl_ir::ArgMode>, Vec<Expr>, Vec<Value>)> =
                    None;
                {
                    let rt = &mut self.proc_rt[pid as usize];
                    if !rt.locals_stack.is_empty() {
                        while let Some(f) = rt.frames.pop() {
                            if let Frame::ProcCall { modes, args, .. } = f {
                                let locals = rt.locals_stack.pop().unwrap_or_default();
                                proc_call_data = Some((modes, args, locals));
                                break;
                            }
                        }
                    }
                }
                if let Some((modes, args, locals)) = proc_call_data {
                    let caller_locals = self.proc_rt[pid as usize].locals_stack.last_mut();
                    match caller_locals {
                        Some(cl) => {
                            let mut caller = std::mem::take(cl);
                            self.copy_back_formals(&modes, &args, &locals, Some(&mut caller));
                            if let Some(top) = self.proc_rt[pid as usize].locals_stack.last_mut() {
                                *top = caller;
                            }
                        }
                        None => {
                            self.copy_back_formals(&modes, &args, &locals, None);
                        }
                    }
                }
                Control::Done
            }
            Stmt::Block(_) => {
                let StmtMeta::Block { list } = meta else {
                    unreachable!("arena meta is built in lockstep with its statement");
                };
                self.proc_rt[pid as usize].frames.push(Frame::block(*list));
                Control::Done
            }
            Stmt::If { cond, .. } => self.stmt_if(pid, cond, meta),
            Stmt::Case {
                expr,
                items,
                matching,
                ..
            } => self.stmt_case(pid, expr, items, *matching, meta),
            Stmt::AssignDelayed {
                lhs,
                rhs,
                delay,
                transport,
            } => self.stmt_assign_delayed(lhs, rhs, delay, *transport),
            Stmt::Assign { lhs, rhs, nba } => self.stmt_assign(pid, lhs, rhs, *nba),
            // Procedural continuous assignment (LRM 9.2.2): one write now,
            // then keep driving in every fixpoint until a `deassign`.
            Stmt::ProcContAssign { lhs, rhs } => self.stmt_proc_cont_assign(lhs, rhs),
            // `deassign` stops the continuous drive; the target keeps the
            // value it held (LRM 9.2.2).
            Stmt::Deassign { lhs } => self.stmt_deassign(lhs),
            Stmt::Delay { time_fs, .. } => self.stmt_delay(pid, *time_fs, meta),
            Stmt::Wait { sens, .. } => self.stmt_wait(pid, sens, meta),
            Stmt::WaitUntil {
                cond,
                sens,
                timeout,
            } => self.stmt_wait_until(pid, cond, sens, timeout),
            Stmt::For { cond, .. } => self.stmt_for(pid, cond, meta),
            Stmt::Repeat { count, .. } => self.stmt_repeat(pid, count, meta),
            Stmt::Break { depth } => Control::Break((*depth).max(1)),
            Stmt::Continue { depth } => Control::Continue((*depth).max(1)),
            Stmt::ExprStmt(e) => {
                self.eval_expr(e, None);
                Control::Done
            }
            Stmt::SysCall { name, args, shapes } => self.stmt_sys_call(pid, name, args, shapes),
        }
    }

    /// `deassign` stops the continuous drive; the target keeps the value it
    /// held (LRM 9.2.2).
    fn stmt_deassign(&mut self, lhs: &Expr) -> Control {
        if let Some(sig) = lhs_sig(lhs) {
            self.remove_pca(sig);
        }
        Control::Done
    }

    fn stmt_delay(&mut self, pid: u32, time_fs: u64, meta: &StmtMeta) -> Control {
        let StmtMeta::Delay { body } = meta else {
            unreachable!("arena meta is built in lockstep with its statement");
        };
        self.proc_rt[pid as usize].frames.push(Frame::block(*body));
        Control::Suspend(self.time + time_fs)
    }

    fn stmt_wait(&mut self, pid: u32, sens: &[Edge], meta: &StmtMeta) -> Control {
        let StmtMeta::Wait { body } = meta else {
            unreachable!("arena meta is built in lockstep with its statement");
        };
        self.proc_rt[pid as usize].frames.push(Frame::block(*body));
        self.park(pid, sens.to_vec());
        Control::Wait
    }

    /// Process-context system task call: process variables are flat
    /// signals, no frame slots.
    /// Process-context system task call. User procedures are pushed as a
    /// ProcCall frame so `wait`/`delay` inside the procedure body suspends
    /// the calling process correctly.
    fn stmt_sys_call(
        &mut self,
        pid: u32,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
    ) -> Control {
        let caller_locals = self.proc_rt[pid as usize].locals_stack.last().cloned();
        let is_builtin = name.starts_with('$')
            || matches!(
                name,
                "display"
                    | "write"
                    | "monitor"
                    | "assert"
                    | "report"
                    | "force"
                    | "release"
                    | "sva_assert"
                    | "error"
                    | "fatal"
                    | "warning"
                    | "info"
                    | "finish"
                    | "stop"
                    | "readmemh"
                    | "readmemb"
                    | "writememh"
                    | "writememb"
                    | "rand_solve"
                    | "deallocate"
            );
        let proc_fi = if is_builtin {
            None
        } else {
            self.func_match_shaped(name, args, shapes, caller_locals.as_ref())
        };
        if let Some(fi) = proc_fi {
            let body = std::sync::Arc::clone(&self.fn_bodies[fi]);
            if hdl_ir::is_bodiless(&body) {
                self.note_no_body_call(&self.flat.functions[fi].name);
                self.sys_call(name, args, shapes, None);
                return Control::Done;
            }
            // Recursion guard: locals_stack depth tracks nested procedure
            // calls on the frame stack. Exceeding max_func_depth means
            // infinite recursion (e.g. OSVVM log() calling itself).
            let depth = self.proc_rt[pid as usize].locals_stack.len();
            if depth >= self.max_func_depth {
                self.fn_recursion
                    .borrow_mut()
                    .get_or_insert(self.flat.functions[fi].name.clone());
                self.emit(SimEvent::Message {
                    scope: self.cur_scope(),
                    text: format!(
                        "error: function call depth exceeded ({} nested calls) at t={} — probable infinite recursion in procedure '{}'; simulation stopped\n",
                        self.max_func_depth,
                        hdl_ir::fmt_time(self.time),
                        self.flat.functions[fi].name,
                    ),
                    time_fs: self.time,
                    span: self.cur_span,
                    severity: Some(crate::events::MessageSeverity::Error),
                });
                self.stopped = true;
                self.error_stopped = true;
                self.proc_rt[pid as usize].frames.clear();
                return Control::Done;
            }
            let body_list = self.fn_body_lists[fi];
            let lvals = self.proc_frame(fi, args, shapes, caller_locals.as_ref());
            let modes = self.flat.functions[fi].modes.clone();
            let args_owned = args.to_vec();
            let rt = &mut self.proc_rt[pid as usize];
            rt.frames.push(Frame::ProcCall {
                fi,
                modes,
                args: args_owned,
            });
            rt.frames.push(Frame::block(body_list));
            rt.locals_stack.push(lvals);
            return Control::Done;
        }
        // Fall through to builtin syscalls — pass the current procedure's
        // locals (if any) so textio/file syscalls referencing procedure-local
        // file handles resolve correctly. Take/put-back to avoid double borrow.
        let has_locals = self.proc_rt[pid as usize].locals_stack.last().is_some();
        if has_locals {
            let mut locals = self
                .proc_rt
                .get_mut(pid as usize)
                .and_then(|rt| rt.locals_stack.last_mut())
                .map(std::mem::take);
            if let Some(ref mut l) = locals {
                self.sys_call(name, args, shapes, Some(l));
            }
            if let (Some(locals), Some(rt)) = (locals, self.proc_rt.get_mut(pid as usize)) {
                if let Some(top) = rt.locals_stack.last_mut() {
                    *top = locals;
                }
            }
        } else {
            self.sys_call(name, args, shapes, None);
        }
        Control::Done
    }

    /// Execute the statement under its own source span: emit the statement
    /// event, latch the span so Message/TestFailed events emitted while it
    /// executes carry a jump-to location, then recurse into the inner
    /// statement (which shares the slot's meta — `Spanned` flattens).
    fn exec_spanned(&mut self, pid: u32, span: Span, inner: &Stmt, meta: &StmtMeta) -> Control {
        if self.stmt_exec_watchers {
            self.emit(SimEvent::StmtExec {
                span,
                time_fs: self.time,
            });
        }
        if self.proc_watch.any && self.proc_watch.mask[pid as usize] {
            self.watch_proc_stmt(pid, span);
        }
        self.cur_span = Some(span);
        self.exec_stmt(pid, inner, meta)
    }

    fn stmt_if(&mut self, pid: u32, cond: &Expr, meta: &StmtMeta) -> Control {
        let c = self.eval_expr(cond, None);
        let StmtMeta::If { then, els } = meta else {
            unreachable!("arena meta is built in lockstep with its statement");
        };
        // No else branch: no frame (the old path pushed a no-op `Null`
        // frame; skipping it is observably identical).
        let branch = if truthy(&c) { Some(*then) } else { *els };
        if let Some(list) = branch {
            self.proc_rt[pid as usize].frames.push(Frame::block(list));
        }
        Control::Done
    }

    /// If `c` is a `$case_range(lo, hi, asc)` choice, return whether `v`
    /// falls inside the range. `None` when `c` is not a range choice.
    pub(super) fn case_range_match(
        &self,
        c: &Expr,
        v: &hdl_ir::value::Value,
        locals: Option<&Vec<hdl_ir::value::Value>>,
    ) -> Option<bool> {
        if let Expr::Call { name, args, .. } = c {
            if name == "$case_range" && args.len() == 3 {
                let lo = self.eval_expr(&args[0], locals);
                let hi = self.eval_expr(&args[1], locals);
                let asc = self.eval_expr(&args[2], locals).to_u64().unwrap_or(1) != 0;
                let (a, b) = if asc {
                    (
                        lo.to_i128_signed(64).unwrap_or(0),
                        hi.to_i128_signed(64).unwrap_or(0),
                    )
                } else {
                    (
                        hi.to_i128_signed(64).unwrap_or(0),
                        lo.to_i128_signed(64).unwrap_or(0),
                    )
                };
                return Some(v.to_i128_signed(64).is_some_and(|x| x >= a && x <= b));
            }
        }
        None
    }

    fn stmt_case(
        &mut self,
        pid: u32,
        expr: &Expr,
        items: &[(Vec<Expr>, Stmt)],
        matching: bool,
        meta: &StmtMeta,
    ) -> Control {
        let v = self.eval_expr(expr, None);
        let StmtMeta::Case {
            items: lists,
            default,
        } = meta
        else {
            unreachable!("arena meta is built in lockstep with its statement");
        };
        let mut chosen: Option<u32> = None;
        for (k, (conds, _body)) in items.iter().enumerate() {
            for c in conds {
                if let Some(hit) = self.case_range_match(c, &v, None) {
                    if hit {
                        chosen = Some(lists[k]);
                        break;
                    }
                    continue;
                }
                let cv = self.eval_expr(c, None);
                let hit = if matching {
                    v.matches_case(&cv)
                } else {
                    let w = v.width().max(cv.width()).max(1);
                    v.resize(w) == cv.resize(w)
                };
                if hit {
                    chosen = Some(lists[k]);
                    break;
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        let chosen = chosen.or(*default);
        if let Some(list) = chosen {
            self.proc_rt[pid as usize].frames.push(Frame::block(list));
        }
        Control::Done
    }

    fn stmt_assign_delayed(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        delay: &Expr,
        transport: bool,
    ) -> Control {
        // VHDL `s <= v after t;`: evaluate now, schedule the update at
        // now + t on the time wheel without suspending the process.
        let v = self.eval_expr(rhs, None);
        let t = self.eval_expr(delay, None).to_u64().unwrap_or(0);
        if t == 0 {
            // Memory-backed target: keep full width, see Stmt::Assign.
            if let Some(sig) = lhs_sig(lhs).filter(|&s| !self.is_mem[s as usize]) {
                let w = self.flat.signals[sig as usize].width;
                let v = self.convert_for_target(lhs, rhs, v, None);
                self.nba
                    .push(NbaTxn::Nba(sig, fit_width(v, w), self.cur_proc));
            } else {
                let lhs = self.concretize_target(lhs);
                self.nba_apply_later(lhs, v);
            }
        } else if let Some(sig) = lhs_sig(lhs).filter(|&s| !self.is_mem[s as usize]) {
            let w = self.flat.signals[sig as usize].width;
            let v = self.convert_for_target(lhs, rhs, v, None);
            let new_time = self.time + t;
            // VHDL LRM 8.4: a new transaction deletes pending transactions
            // from the same driver at or after its time; the inertial
            // rejection window [new_time - delay, new_time] also removes
            // swallowed pulses (transport skips pulse rejection).
            let reject = if transport { 0 } else { t };
            self.delete_pending_nba(sig, new_time, reject, self.cur_proc);
            let fv = fit_width(v, w);
            self.push_time_event(new_time, Ev::Nba(sig, fv, self.cur_proc));
        } else {
            let lhs = self.concretize_target(lhs);
            self.push_time_event(self.time + t, Ev::NbaExpr(lhs, v, self.cur_proc));
        }
        Control::Done
    }

    fn stmt_assign(&mut self, pid: u32, lhs: &Expr, rhs: &Expr, nba: bool) -> Control {
        let v = self.eval_assign_rhs(lhs, rhs, None);
        // Inside a procedure body, an LHS whose root Sig has slot < locals.len()
        // targets a local variable — write it via the locals stack.
        let is_local = {
            let rt = &self.proc_rt[pid as usize];
            let root = super::local_slot::target_root(lhs);
            matches!(root, Some(Expr::Sig(s)) if rt.locals_stack.last().is_some_and(|l| (*s as usize) < l.len()))
        };
        if is_local {
            // If this is an NBA signal assignment to a signal formal (out/inout),
            // forward the NBA to the actual signal so intermediate values are
            // scheduled (not just the final copy-back value).
            if nba {
                let rt = &self.proc_rt[pid as usize];
                let formal_slot = match super::local_slot::target_root(lhs) {
                    Some(Expr::Sig(s)) => *s as usize,
                    _ => 0,
                };
                // Find the ProcCall frame to get modes/args.
                let proc_info = rt.frames.iter().rev().find_map(|f| match f {
                    Frame::ProcCall { modes, args, .. } => Some((modes.clone(), args.clone())),
                    _ => None,
                });
                if let Some((modes, args)) = proc_info {
                    // formal slot s corresponds to formal index s-1 (slot 0 = return)
                    let fi = formal_slot.saturating_sub(1);
                    if matches!(
                        modes.get(fi),
                        Some(hdl_ir::ArgMode::Out | hdl_ir::ArgMode::Inout)
                    ) && args.get(fi).is_some()
                    {
                        let actual = &args[fi];
                        // Schedule NBA on the actual signal.
                        if let Some(sig) = lhs_sig(actual) {
                            let w = self.flat.signals[sig as usize].width;
                            let fv = fit_width(v.clone(), w);
                            self.nba.push(NbaTxn::Nba(sig, fv, self.cur_proc));
                        }
                    }
                }
            }
            let v = self.convert_for_target(lhs, rhs, v, None);
            // Take locals out of the stack to avoid double-borrow, write, put back.
            let mut locals = self
                .proc_rt
                .get_mut(pid as usize)
                .and_then(|rt| rt.locals_stack.last_mut())
                .map(std::mem::take);
            if let Some(ref mut l) = locals {
                super::local_slot::assign_local_slot(self, l, lhs, v);
            }
            if let (Some(locals), Some(rt)) = (locals, self.proc_rt.get_mut(pid as usize)) {
                if let Some(top) = rt.locals_stack.last_mut() {
                    *top = locals;
                }
            }
            return Control::Done;
        }
        if nba {
            self.stmt_assign_nba(lhs, rhs, v);
        } else {
            let v = self.convert_for_target(lhs, rhs, v, None);
            self.assign_to(lhs, v, None);
        }
        Control::Done
    }

    /// The NBA arm of [`Self::stmt_assign`]: a memory-backed signal must not
    /// take the scalar NBA fast path — `vals` holds only the element width,
    /// so `v.resize(w)` would truncate a whole-array RHS
    /// (`int_sig <= input & int_sig(0 to …)`) to one bit before
    /// `mem_distribute` ever sees it. Route it through the expression path,
    /// which distributes across words.
    fn stmt_assign_nba(&mut self, lhs: &Expr, rhs: &Expr, v: Value) {
        if let Some(sig) = lhs_sig(lhs).filter(|&s| !self.is_mem[s as usize]) {
            let w = self.flat.signals[sig as usize].width;
            let v = self.convert_for_target(lhs, rhs, v, None);
            self.nba
                .push(NbaTxn::Nba(sig, fit_width(v, w), self.cur_proc));
        } else {
            // Memory/part write with NBA: capture the target
            // address now, apply in the NBA region.
            let lhs = self.concretize_target(lhs);
            self.nba_apply_later(lhs, v);
        }
    }

    fn stmt_proc_cont_assign(&mut self, lhs: &Expr, rhs: &Expr) -> Control {
        let v = self.eval_assign_rhs(lhs, rhs, None);
        let v = self.convert_for_target(lhs, rhs, v, None);
        self.assign_to(lhs, v.clone(), None);
        match lhs_sig(lhs) {
            Some(sig) => {
                // A later PCA on the same target replaces the earlier
                // one (the LRM lvalue is a simple variable). The drive
                // list owns its copies and its dependence set — the
                // registration helper clones once and classifies.
                self.register_pca(sig, lhs, rhs, 0);
            }
            None => self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!(
                    "error: procedural continuous assignment target must be a simple variable at t={}\n",
                    fmt_time(self.time)
                ),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Error),
            }),
        }
        Control::Done
    }

    fn stmt_wait_until(
        &mut self,
        pid: u32,
        cond: &Option<Expr>,
        sens: &[Edge],
        timeout: &Option<Expr>,
    ) -> Control {
        // LRM 8.1: the timeout expression is evaluated once, when the
        // wait executes. `None` → no timeout (park until an edge).
        let deadline = match timeout {
            Some(t) => {
                let v = self.eval_expr(t, None);
                self.time.saturating_add(v.to_u64().unwrap_or(0))
            }
            None => u64::MAX,
        };
        self.wait_gen += 1;
        let gen = self.wait_gen;
        self.proc_rt[pid as usize]
            .frames
            .push(Frame::WaitUntilCheck {
                cond: cond.clone(),
                edges: sens.to_vec(),
                deadline,
                gen,
            });
        let edges = sens.to_vec();
        if self.trace_on {
            self.trace(format!(
                "{}: wait until ({} edges, deadline {})",
                self.flat.procs[pid as usize].origin,
                edges.len(),
                if deadline == u64::MAX {
                    "none".to_string()
                } else {
                    format!("{deadline}")
                }
            ));
        }
        if !edges.is_empty() {
            self.park(pid, edges);
        }
        if deadline != u64::MAX {
            self.push_time_event(deadline, Ev::WaitTimeout(pid, gen));
        }
        Control::Wait
    }

    fn stmt_for(&mut self, pid: u32, cond: &Expr, meta: &StmtMeta) -> Control {
        let StmtMeta::For { init, step, body } = meta else {
            unreachable!("arena meta is built in lockstep with its statement");
        };
        // Push the loop marker, then run init above it. The marker
        // drives step/re-test each time the body frame finishes, so
        // delays and event waits inside the body suspend correctly.
        // The condition clones once per loop entry (it is re-evaluated
        // from the frame each iteration); step/body are arena ids.
        self.proc_rt[pid as usize].frames.push(Frame::ForIter {
            cond: cond.clone(),
            step: *step,
            body: *body,
            after_body: false,
        });
        // Run init directly (a 1-element arena list), as the old path
        // recursively executed the init statement.
        let sl = self.stmt_lists[*init as usize].clone();
        self.exec_stmt(pid, &sl.stmts[0], &sl.meta[0])
    }

    fn stmt_repeat(&mut self, pid: u32, count: &Expr, meta: &StmtMeta) -> Control {
        let v = self.eval_expr(count, None);
        let remaining = v.to_u64().map(|u| u as i64).unwrap_or(0);
        let StmtMeta::Repeat { body } = meta else {
            unreachable!("arena meta is built in lockstep with its statement");
        };
        self.proc_rt[pid as usize].frames.push(Frame::RepeatIter {
            remaining,
            body: *body,
            after_body: false,
        });
        Control::Done
    }

    /// Freeze the index/bound expressions of an assignment target to their
    /// values *now*, so a deferred (NBA-region) write uses the address that was
    /// current when the assignment executed — not whatever the index signals
    /// hold by the time the NBA region runs.
    pub(super) fn concretize_target(&mut self, lhs: &Expr) -> Expr {
        match lhs {
            Expr::Lit(v) => Expr::Lit(v.clone()),
            Expr::Real(x) => Expr::Real(*x),
            Expr::Sig(s) => Expr::Sig(*s),
            Expr::Hier(_) => lhs.clone(),
            Expr::SigAttr { sig, attr } => Expr::SigAttr { sig: *sig, attr },
            Expr::Idx { e, i } => self.concretize_idx(e, i),
            Expr::Sel { e, msb, lsb } => self.concretize_sel(e, msb, lsb),
            Expr::Bin { op, l, r } => Expr::Bin {
                op: *op,
                l: Box::new(self.concretize_target(l)),
                r: Box::new(self.concretize_target(r)),
            },
            Expr::Un { op, e } => Expr::Un {
                op: *op,
                e: Box::new(self.concretize_target(e)),
            },
            Expr::Cond { c, t, e } => Expr::Cond {
                c: Box::new(self.concretize_target(c)),
                t: Box::new(self.concretize_target(t)),
                e: Box::new(self.concretize_target(e)),
            },
            Expr::Call { name, args, shapes } => self.concretize_call(name, args, shapes),
            Expr::Concat(es) => {
                Expr::Concat(es.iter().map(|e| self.concretize_target(e)).collect())
            }
            Expr::Stream { e, slice } => Expr::Stream {
                e: Box::new(self.concretize_target(e)),
                slice: *slice,
            },
            Expr::Replicate { count, e } => Expr::Replicate {
                count: Box::new(Expr::Lit(self.eval_expr(count, None))),
                e: Box::new(self.concretize_target(e)),
            },
            Expr::Rising(e)
            | Expr::Prev(e)
            | Expr::Falling(e)
            | Expr::ToInt(e)
            | Expr::Signed(e) => self.concretize_wrap(lhs, e),
            Expr::ToString { .. } | Expr::Resize { .. } => self.concretize_struct(lhs),
        }
    }

    /// The struct-shaped target arms (`to_string`, `resize`): the operand
    /// concretizes, the scalar fields carry over.
    fn concretize_struct(&mut self, lhs: &Expr) -> Expr {
        match lhs {
            Expr::ToString {
                e,
                boolean,
                enum_lits,
            } => Expr::ToString {
                e: Box::new(self.concretize_target(e)),
                boolean: *boolean,
                enum_lits: enum_lits.clone(),
            },
            Expr::Resize { e, width, signed } => Expr::Resize {
                e: Box::new(self.concretize_target(e)),
                width: *width,
                signed: *signed,
            },
            _ => lhs.clone(),
        }
    }

    /// A unary-wrapped target keeps its wrapper, with the operand
    /// concretized (matched by tag — every arm here has exactly one
    /// operand child).
    fn concretize_wrap(&mut self, lhs: &Expr, e: &Expr) -> Expr {
        let inner = Box::new(self.concretize_target(e));
        match lhs {
            Expr::Rising(_) => Expr::Rising(inner),
            Expr::Prev(_) => Expr::Prev(inner),
            Expr::Falling(_) => Expr::Falling(inner),
            Expr::ToInt(_) => Expr::ToInt(inner),
            _ => Expr::Signed(inner),
        }
    }

    /// Concretize an indexed target: the index evaluates now, the base
    /// recurses.
    fn concretize_idx(&mut self, e: &Expr, i: &Expr) -> Expr {
        let a = self.eval_expr(i, None);
        Expr::Idx {
            e: Box::new(self.concretize_target(e)),
            i: Box::new(Expr::Lit(a)),
        }
    }

    /// Concretize a sliced target: both bounds evaluate now, the base
    /// recurses.
    fn concretize_sel(&mut self, e: &Expr, msb: &Expr, lsb: &Expr) -> Expr {
        let m = self.eval_expr(msb, None);
        let l = self.eval_expr(lsb, None);
        Expr::Sel {
            e: Box::new(self.concretize_target(e)),
            msb: Box::new(Expr::Lit(m)),
            lsb: Box::new(Expr::Lit(l)),
        }
    }

    /// Concretize a call target: the shape binds' lo/asc evaluate now
    /// (they index the target), the arguments recurse.
    fn concretize_call(&mut self, name: &str, args: &[Expr], shapes: &[ShapeBind]) -> Expr {
        Expr::Call {
            name: name.to_string(),
            args: args.iter().map(|a| self.concretize_target(a)).collect(),
            shapes: shapes
                .iter()
                .map(|b| ShapeBind {
                    formal: b.formal,
                    lo: self.concretize_target(&b.lo),
                    asc: self.concretize_target(&b.asc),
                    dims: b
                        .dims
                        .iter()
                        .map(|(lo, n)| (self.concretize_target(lo), self.concretize_target(n)))
                        .collect(),
                    ty: b.ty.clone(),
                })
                .collect(),
        }
    }

    pub(super) fn nba_apply_later(&mut self, lhs: Expr, v: Value) {
        // Part-select/concat/memory NBA: wrap as a synthetic one-shot assign
        // executed in the NBA region via a synthetic process-less path. Phase 1:
        // apply immediately if the target is a plain signal; else defer via a
        // queued closure is not possible — so store as (lhs, v) in a side list.
        self.nba.push(NbaTxn::NbaExpr(lhs, v, self.cur_proc));
    }
}
