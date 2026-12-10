//! Signal-reference collection over the IR: `Expr::collect_sigs` and
//! `Stmt::collect_sigs` — every `SigId` an expression or statement reads,
//! used for `@*` sensitivity and VHDL `(ALL)` lists. Split out of `ir.rs`
//! to keep it at its standards baseline.

use super::{Edge, Expr, SigId, Stmt};

impl Expr {
    /// All signal ids referenced by this expression (for `@*` sensitivity).
    pub fn collect_sigs(&self, out: &mut Vec<SigId>) {
        match self {
            Expr::Lit(_) | Expr::Real(_) | Expr::Hier(_) => {}
            Expr::SigAttr { sig, .. } => out.push(*sig),
            Expr::Sig(s) => out.push(*s),
            Expr::Bin { l, r, .. } => {
                l.collect_sigs(out);
                r.collect_sigs(out);
            }
            Expr::Un { e, .. } => e.collect_sigs(out),
            Expr::Cond { c, t, e } => {
                c.collect_sigs(out);
                t.collect_sigs(out);
                e.collect_sigs(out);
            }
            Expr::Call { args, shapes, .. } => {
                for a in args {
                    a.collect_sigs(out);
                }
                for b in shapes {
                    b.lo.collect_sigs(out);
                    b.asc.collect_sigs(out);
                }
            }
            Expr::Stream { e, .. } => e.collect_sigs(out),
            Expr::Concat(parts) => {
                for p in parts {
                    p.collect_sigs(out);
                }
            }
            Expr::Replicate { count, e } => {
                count.collect_sigs(out);
                e.collect_sigs(out);
            }
            Expr::Sel { e, msb, lsb } => {
                e.collect_sigs(out);
                msb.collect_sigs(out);
                lsb.collect_sigs(out);
            }
            Expr::Idx { e, i } => {
                e.collect_sigs(out);
                i.collect_sigs(out);
            }
            Expr::Rising(e)
            | Expr::Falling(e)
            | Expr::Prev(e)
            | Expr::ToInt(e)
            | Expr::ToString { e, .. } => e.collect_sigs(out),
            Expr::Resize { e, .. } => e.collect_sigs(out),
            Expr::Signed(e) => e.collect_sigs(out),
        }
    }
}

impl Stmt {
    pub fn collect_sigs(&self, out: &mut Vec<SigId>) {
        match self {
            Stmt::Spanned { inner, .. } => inner.collect_sigs(out),
            Stmt::Return(e) => e.collect_sigs(out),
            Stmt::Block(ss) => {
                for s in ss {
                    s.collect_sigs(out);
                }
            }
            Stmt::If { cond, then, els } => {
                cond.collect_sigs(out);
                then.collect_sigs(out);
                if let Some(e) = els {
                    e.collect_sigs(out);
                }
            }
            Stmt::Case {
                expr,
                items,
                default,
                ..
            } => case_sigs(expr, items, default.as_deref(), out),
            Stmt::Assign { rhs, .. } => assign_sigs(rhs, None, out),
            Stmt::ProcContAssign { rhs, .. } => assign_sigs(rhs, None, out),
            Stmt::Deassign { lhs } => lhs.collect_sigs(out),
            Stmt::AssignDelayed { rhs, delay, .. } => assign_sigs(rhs, Some(delay), out),
            Stmt::Delay { stmt, .. } => stmt.collect_sigs(out),
            Stmt::Wait { sens, body } => {
                edge_sigs(sens, out);
                body.collect_sigs(out);
            }
            Stmt::WaitUntil {
                cond,
                sens,
                timeout,
            } => wait_until_sigs(cond.as_ref(), sens, timeout.as_ref(), out),
            Stmt::SysCall { args, .. } => syscall_sigs(args, out),
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => for_sigs(init, cond, step, body, out),
            Stmt::Repeat { count, body } => {
                count.collect_sigs(out);
                body.collect_sigs(out);
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
            Stmt::ExprStmt(e) => e.collect_sigs(out),
            Stmt::Null => {}
        }
    }
}

/// An assignment reads the LHS roots and the RHS — plus the delay expression
/// of a delayed assignment.
/// A procedural/concurrent assignment contributes its RHS reads (and delay
/// expression) to an implicit sensitivity set — never the target. `process
/// (all)` (VHDL-2008 §11.3) and Verilog `@*` are sensitive to the signals
/// the statement READS; a target that is also an RHS reference is collected
/// through that reference. Collecting the target would make a `process(all)`
/// wake on its own output: every two-step assign (default-then-value, e.g.
/// `r <= (others => '0'); CASE ... r <= v;`) emits an intermediate event
/// that re-triggers the process — an unbounded zero-delay loop (seen on
/// multistream_operator_stage's `process(all)` blocks). Callers that need
/// the referenced target too (BMC classification, frame-slot liveness)
/// collect the lhs explicitly at the call site.
fn assign_sigs(rhs: &Expr, delay: Option<&Expr>, out: &mut Vec<SigId>) {
    rhs.collect_sigs(out);
    if let Some(d) = delay {
        d.collect_sigs(out);
    }
}

/// A case statement reads its selector, every choice expression, and every body.
fn case_sigs(
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    out: &mut Vec<SigId>,
) {
    expr.collect_sigs(out);
    for (conds, body) in items {
        for c in conds {
            c.collect_sigs(out);
        }
        body.collect_sigs(out);
    }
    if let Some(d) = default {
        d.collect_sigs(out);
    }
}

/// A wait parks on the listed edges: every edge's signal is read.
fn edge_sigs(sens: &[Edge], out: &mut Vec<SigId>) {
    for e in sens {
        out.push(e.sig);
    }
}

/// `wait until cond [for T]` reads the edge signals, the resume condition,
/// and the timeout expression.
fn wait_until_sigs(
    cond: Option<&Expr>,
    sens: &[Edge],
    timeout: Option<&Expr>,
    out: &mut Vec<SigId>,
) {
    edge_sigs(sens, out);
    if let Some(c) = cond {
        c.collect_sigs(out);
    }
    if let Some(t) = timeout {
        t.collect_sigs(out);
    }
}

/// A system call reads every argument expression.
fn syscall_sigs(args: &[Expr], out: &mut Vec<SigId>) {
    for a in args {
        a.collect_sigs(out);
    }
}

/// A `for` loop reads its init, condition, step, and body.
fn for_sigs(init: &Stmt, cond: &Expr, step: &Stmt, body: &Stmt, out: &mut Vec<SigId>) {
    init.collect_sigs(out);
    cond.collect_sigs(out);
    step.collect_sigs(out);
    body.collect_sigs(out);
}

impl Expr {
    /// All call target names referenced by this expression (user function
    /// calls and system-function names) — used for impurity/nondeterminism
    /// checks (`$random`, `$time`, …) without evaluating anything.
    pub fn collect_call_names(&self, out: &mut Vec<String>) {
        match self {
            Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => {}
            Expr::Bin { l, r, .. } => {
                l.collect_call_names(out);
                r.collect_call_names(out);
            }
            Expr::Un { e, .. }
            | Expr::ToInt(e)
            | Expr::Signed(e)
            | Expr::Stream { e, .. }
            | Expr::Resize { e, .. }
            | Expr::ToString { e, .. } => e.collect_call_names(out),
            Expr::Cond { c, t, e } => {
                c.collect_call_names(out);
                t.collect_call_names(out);
                e.collect_call_names(out);
            }
            Expr::Call { name, args, shapes } => {
                out.push(name.clone());
                for a in args {
                    a.collect_call_names(out);
                }
                for b in shapes {
                    b.lo.collect_call_names(out);
                    b.asc.collect_call_names(out);
                }
            }
            Expr::Concat(parts) => {
                for p in parts {
                    p.collect_call_names(out);
                }
            }
            Expr::Replicate { count, e } => {
                count.collect_call_names(out);
                e.collect_call_names(out);
            }
            Expr::Sel { e, msb, lsb } => {
                e.collect_call_names(out);
                msb.collect_call_names(out);
                lsb.collect_call_names(out);
            }
            Expr::Idx { e, i } => {
                e.collect_call_names(out);
                i.collect_call_names(out);
            }
            Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) => e.collect_call_names(out),
        }
    }
}

impl Stmt {
    /// All call target names referenced by this statement (expression calls
    /// plus system calls) \u2014 see [`Expr::collect_call_names`].
    pub fn collect_call_names(&self, out: &mut Vec<String>) {
        match self {
            Stmt::Spanned { inner, .. } => inner.collect_call_names(out),
            Stmt::Return(e) => e.collect_call_names(out),
            Stmt::ExprStmt(e) => e.collect_call_names(out),
            Stmt::Block(ss) => collect_call_names_list(ss, out),
            Stmt::If { cond, then, els } => {
                cond.collect_call_names(out);
                then.collect_call_names(out);
                if let Some(e) = els {
                    e.collect_call_names(out);
                }
            }
            Stmt::Case {
                expr,
                items,
                default,
                ..
            } => {
                expr.collect_call_names(out);
                for (cs, b) in items {
                    for c in cs {
                        c.collect_call_names(out);
                    }
                    b.collect_call_names(out);
                }
                if let Some(d) = default {
                    d.collect_call_names(out);
                }
            }
            Stmt::Assign { lhs, rhs, .. } | Stmt::ProcContAssign { lhs, rhs } => {
                lhs.collect_call_names(out);
                rhs.collect_call_names(out);
            }
            other => other.collect_call_names_rest(out),
        }
    }

    /// The remaining statement forms: delayed assigns, waits, syscalls,
    /// loops. Split out to keep `collect_call_names` under the line limit.
    fn collect_call_names_rest(&self, out: &mut Vec<String>) {
        match self {
            Stmt::AssignDelayed {
                lhs, rhs, delay, ..
            } => {
                lhs.collect_call_names(out);
                rhs.collect_call_names(out);
                delay.collect_call_names(out);
            }
            Stmt::Deassign { lhs } => lhs.collect_call_names(out),
            Stmt::Delay { stmt, .. } => stmt.collect_call_names(out),
            Stmt::Wait { sens, body } => {
                collect_call_names_edges(sens, out);
                body.collect_call_names(out);
            }
            Stmt::WaitUntil {
                cond,
                sens,
                timeout,
            } => {
                if let Some(c) = cond {
                    c.collect_call_names(out);
                }
                collect_call_names_edges(sens, out);
                if let Some(t) = timeout {
                    t.collect_call_names(out);
                }
            }
            Stmt::SysCall { name, args, .. } => {
                out.push(name.clone());
                for a in args {
                    a.collect_call_names(out);
                }
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                init.collect_call_names(out);
                cond.collect_call_names(out);
                step.collect_call_names(out);
                body.collect_call_names(out);
            }
            Stmt::Repeat { count, body } => {
                count.collect_call_names(out);
                body.collect_call_names(out);
            }
            _ => {}
        }
    }
}

/// Call names of a statement list.
fn collect_call_names_list(ss: &[Stmt], out: &mut Vec<String>) {
    for s in ss {
        s.collect_call_names(out);
    }
}

/// Call names inside edge `iff` conditions.
fn collect_call_names_edges(sens: &[Edge], out: &mut Vec<String>) {
    for e in sens {
        if let Some(c) = &e.iff {
            c.collect_call_names(out);
        }
    }
}

impl Expr {
    /// Signals read by an lvalue's index/selector expressions (`mem(i) <= v`
    /// reads `i`; `s(a downto b) <= v` reads `a`/`b`). The driven root itself
    /// is excluded — it is written, not read.
    pub fn collect_lvalue_reads(&self, out: &mut Vec<SigId>) {
        match self {
            Expr::Idx { e, i } => {
                i.collect_sigs(out);
                e.collect_lvalue_reads(out);
            }
            Expr::Sel { e, msb, lsb } => {
                msb.collect_sigs(out);
                lsb.collect_sigs(out);
                e.collect_lvalue_reads(out);
            }
            Expr::Concat(parts) => {
                for p in parts {
                    p.collect_lvalue_reads(out);
                }
            }
            _ => {}
        }
    }
}

impl Expr {
    /// Driven roots of an lvalue expression: the `Sig` at the bottom of an
    /// Idx/Sel chain (`mem[i] = x` drives `mem`), each concat part, or — for
    /// anything dynamic — every signal it reads.
    pub fn collect_driven(&self, out: &mut Vec<SigId>) {
        match self {
            Expr::Sig(id) => out.push(*id),
            Expr::Idx { e, .. } | Expr::Sel { e, .. } => e.collect_driven(out),
            Expr::Concat(parts) => {
                for p in parts {
                    p.collect_driven(out);
                }
            }
            other => other.collect_sigs(out),
        }
    }
}

impl Stmt {
    /// All signals this statement reads, including assignment-target
    /// index/selector expressions — `collect_sigs` alone misses `i` in
    /// `mem(i) <= v`. Used by the parallel partitioner's reader analysis.
    pub fn collect_read_sigs(&self, out: &mut Vec<SigId>) {
        self.collect_sigs(out);
        self.collect_lvalue_reads(out);
    }

    fn collect_lvalue_reads(&self, out: &mut Vec<SigId>) {
        match self {
            Stmt::Spanned { inner, .. } => inner.collect_lvalue_reads(out),
            Stmt::Assign { lhs, .. }
            | Stmt::ProcContAssign { lhs, .. }
            | Stmt::AssignDelayed { lhs, .. }
            | Stmt::Deassign { lhs } => lhs.collect_lvalue_reads(out),
            Stmt::Block(ss) => {
                for s in ss {
                    s.collect_lvalue_reads(out);
                }
            }
            Stmt::If { then, els, .. } => {
                then.collect_lvalue_reads(out);
                if let Some(e) = els {
                    e.collect_lvalue_reads(out);
                }
            }
            Stmt::Case { items, default, .. } => {
                for (_, b) in items {
                    b.collect_lvalue_reads(out);
                }
                if let Some(d) = default {
                    d.collect_lvalue_reads(out);
                }
            }
            Stmt::Delay { stmt, .. } => stmt.collect_lvalue_reads(out),
            Stmt::Wait { body, .. } => body.collect_lvalue_reads(out),
            Stmt::For {
                init, step, body, ..
            } => {
                init.collect_lvalue_reads(out);
                step.collect_lvalue_reads(out);
                body.collect_lvalue_reads(out);
            }
            Stmt::Repeat { body, .. } => body.collect_lvalue_reads(out),
            _ => {}
        }
    }
}

impl Stmt {
    /// Driven roots of non-blocking (`<=` / VHDL signal assignment) forms
    /// only — those writes land in the NBA region and are delta-delayed.
    pub fn collect_nba_driven(&self, out: &mut Vec<SigId>) {
        match self {
            Stmt::Spanned { inner, .. } => inner.collect_nba_driven(out),
            Stmt::Assign { lhs, nba, .. } => {
                if *nba {
                    lhs.collect_driven(out);
                }
            }
            Stmt::AssignDelayed { lhs, .. } => lhs.collect_driven(out),
            Stmt::Block(ss) => {
                for s in ss {
                    s.collect_nba_driven(out);
                }
            }
            Stmt::If { then, els, .. } => {
                then.collect_nba_driven(out);
                if let Some(e) = els {
                    e.collect_nba_driven(out);
                }
            }
            Stmt::Case { items, default, .. } => {
                for (_, b) in items {
                    b.collect_nba_driven(out);
                }
                if let Some(d) = default {
                    d.collect_nba_driven(out);
                }
            }
            Stmt::Delay { stmt, .. } => stmt.collect_nba_driven(out),
            Stmt::Wait { body, .. } => body.collect_nba_driven(out),
            Stmt::For {
                init, step, body, ..
            } => {
                init.collect_nba_driven(out);
                step.collect_nba_driven(out);
                body.collect_nba_driven(out);
            }
            Stmt::Repeat { body, .. } => body.collect_nba_driven(out),
            _ => {}
        }
    }
}

impl Stmt {
    /// All signal ids this statement drives (lvalue roots of its assignment
    /// forms) — used for ownership/partitioning analyses.
    pub fn collect_driven(&self, out: &mut Vec<SigId>) {
        match self {
            Stmt::Spanned { inner, .. } => inner.collect_driven(out),
            Stmt::Assign { lhs, .. }
            | Stmt::ProcContAssign { lhs, .. }
            | Stmt::Deassign { lhs } => lhs.collect_driven(out),
            Stmt::AssignDelayed { lhs, .. } => lhs.collect_driven(out),
            Stmt::Block(ss) => {
                for s in ss {
                    s.collect_driven(out);
                }
            }
            Stmt::If { then, els, .. } => {
                then.collect_driven(out);
                if let Some(e) = els {
                    e.collect_driven(out);
                }
            }
            Stmt::Case { items, default, .. } => {
                for (_, b) in items {
                    b.collect_driven(out);
                }
                if let Some(d) = default {
                    d.collect_driven(out);
                }
            }
            Stmt::Delay { stmt, .. } => stmt.collect_driven(out),
            Stmt::Wait { body, .. } => body.collect_driven(out),
            Stmt::WaitUntil { .. } => {}
            Stmt::For {
                init, step, body, ..
            } => {
                init.collect_driven(out);
                step.collect_driven(out);
                body.collect_driven(out);
            }
            Stmt::Repeat { body, .. } => body.collect_driven(out),
            Stmt::SysCall { .. }
            | Stmt::Return(_)
            | Stmt::ExprStmt(_)
            | Stmt::Break { .. }
            | Stmt::Continue { .. }
            | Stmt::Null => {}
        }
    }
}
