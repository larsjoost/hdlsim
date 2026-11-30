//! Signal-reference collection over the IR: `Expr::collect_sigs` and
//! `Stmt::collect_sigs` — every `SigId` an expression or statement reads,
//! used for `@*` sensitivity and VHDL `(ALL)` lists. Split out of `ir.rs`
//! to keep it at its standards baseline.

use super::{Edge, Expr, SigId, Stmt};

impl Expr {
    /// All signal ids referenced by this expression (for `@*` sensitivity).
    pub fn collect_sigs(&self, out: &mut Vec<SigId>) {
        match self {
            Expr::Lit(_) | Expr::Real(_) => {}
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
            Stmt::Break | Stmt::Continue => {}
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
