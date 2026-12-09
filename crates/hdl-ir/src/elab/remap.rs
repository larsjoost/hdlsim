//! Signal-id remapping after flattening: rewrite `Expr`/`Stmt` trees from a
//! module-local signal space into the flat instance-qualified space. Split
//! out of `elab.rs` to keep it at its standards baseline; re-exported
//! unchanged.

/// Remap all signal ids in an expression through `map`.
use super::*;

pub fn remap_expr(e: &Expr, map: &[FlatSigId]) -> Expr {
    match e {
        Expr::Lit(v) => Expr::Lit(v.clone()),
        Expr::Real(x) => Expr::Real(*x),
        Expr::Sig(s) => Expr::Sig(map[*s as usize]),
        Expr::Bin { op, l, r } => Expr::Bin {
            op: *op,
            l: Box::new(remap_expr(l, map)),
            r: Box::new(remap_expr(r, map)),
        },
        Expr::Un { op, e } => Expr::Un {
            op: *op,
            e: Box::new(remap_expr(e, map)),
        },
        Expr::Cond { c, t, e } => Expr::Cond {
            c: Box::new(remap_expr(c, map)),
            t: Box::new(remap_expr(t, map)),
            e: Box::new(remap_expr(e, map)),
        },
        Expr::Call { name, args, shapes } => remap_call(name, args, shapes, map),
        Expr::Concat(parts) => Expr::Concat(parts.iter().map(|p| remap_expr(p, map)).collect()),
        Expr::Stream { e, slice } => Expr::Stream {
            e: Box::new(remap_expr(e, map)),
            slice: *slice,
        },
        Expr::Replicate { count, e } => Expr::Replicate {
            count: Box::new(remap_expr(count, map)),
            e: Box::new(remap_expr(e, map)),
        },
        Expr::Rising(e) => Expr::Rising(Box::new(remap_expr(e, map))),
        Expr::Prev(e) => Expr::Prev(Box::new(remap_expr(e, map))),
        Expr::Falling(e) => Expr::Falling(Box::new(remap_expr(e, map))),
        Expr::ToInt(e) => Expr::ToInt(Box::new(remap_expr(e, map))),
        Expr::ToString { .. } | Expr::Resize { .. } | Expr::SigAttr { .. } => remap_struct(e, map),
        Expr::Signed(e) => Expr::Signed(Box::new(remap_expr(e, map))),
        Expr::Sel { e, msb, lsb } => remap_sel(e, msb, lsb, map),
        Expr::Idx { e, i } => remap_idx(e, i, map),
    }
}

/// The struct-shaped remap arms (`to_string`, `resize`, `sig'attr`):
/// re-dispatch on the node's own shape.
fn remap_struct(e: &Expr, map: &[FlatSigId]) -> Expr {
    match e {
        Expr::ToString {
            e,
            boolean,
            enum_lits,
        } => Expr::ToString {
            e: Box::new(remap_expr(e, map)),
            boolean: *boolean,
            enum_lits: enum_lits.clone(),
        },
        Expr::Resize { e, width, signed } => Expr::Resize {
            e: Box::new(remap_expr(e, map)),
            width: *width,
            signed: *signed,
        },
        Expr::SigAttr { sig, attr } => Expr::SigAttr {
            sig: map[*sig as usize],
            attr,
        },
        _ => e.clone(),
    }
}

/// A call remaps its name (unchanged), every argument, and every shape binding.
fn remap_call(name: &str, args: &[Expr], shapes: &[ShapeBind], map: &[FlatSigId]) -> Expr {
    Expr::Call {
        name: name.to_string(),
        args: args.iter().map(|a| remap_expr(a, map)).collect(),
        shapes: remap_shapes(shapes, map),
    }
}

/// Shape bindings remap their range bounds; the formal name is untouched.
fn remap_shapes(shapes: &[ShapeBind], map: &[FlatSigId]) -> Vec<ShapeBind> {
    shapes
        .iter()
        .map(|b| ShapeBind {
            formal: b.formal,
            lo: remap_expr(&b.lo, map),
            asc: remap_expr(&b.asc, map),
            dims: b
                .dims
                .iter()
                .map(|(lo, n)| (remap_expr(lo, map), remap_expr(n, map)))
                .collect(),
            ty: b.ty.clone(),
        })
        .collect()
}

/// A bit-select remaps its base and both bounds.
fn remap_sel(e: &Expr, msb: &Expr, lsb: &Expr, map: &[FlatSigId]) -> Expr {
    Expr::Sel {
        e: Box::new(remap_expr(e, map)),
        msb: Box::new(remap_expr(msb, map)),
        lsb: Box::new(remap_expr(lsb, map)),
    }
}

/// An indexed element remaps its base and its index.
fn remap_idx(e: &Expr, i: &Expr, map: &[FlatSigId]) -> Expr {
    Expr::Idx {
        e: Box::new(remap_expr(e, map)),
        i: Box::new(remap_expr(i, map)),
    }
}

pub fn remap_stmt(s: &Stmt, map: &[FlatSigId]) -> Stmt {
    match s {
        Stmt::Spanned { span, inner } => Stmt::Spanned {
            span: *span,
            inner: Box::new(remap_stmt(inner, map)),
        },
        Stmt::Block(ss) => Stmt::Block(ss.iter().map(|s| remap_stmt(s, map)).collect()),
        Stmt::Return(e) => Stmt::Return(Box::new(remap_expr(e, map))),
        Stmt::If { cond, then, els } => remap_if(cond, then, els.as_deref(), map),
        Stmt::Case {
            expr,
            items,
            default,
            matching,
        } => remap_case(expr, items, default.as_deref(), *matching, map),
        Stmt::Assign { lhs, rhs, nba } => remap_assign(lhs, rhs, *nba, map),
        Stmt::ProcContAssign { lhs, rhs } => remap_proc_cont_assign(lhs, rhs, map),
        Stmt::Deassign { lhs } => remap_deassign(lhs, map),
        Stmt::AssignDelayed {
            lhs,
            rhs,
            delay,
            transport,
        } => remap_assign_delayed(lhs, rhs, delay, *transport, map),
        Stmt::Delay { time_fs, stmt } => remap_delay(*time_fs, stmt, map),
        Stmt::Wait { sens, body } => remap_wait(sens, body, map),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => remap_wait_until(cond.as_ref(), sens, timeout.as_ref(), map),
        Stmt::SysCall { name, args, shapes } => remap_syscall(name, args, shapes, map),
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => remap_for(init, cond, step, body, map),
        Stmt::Repeat { count, body } => remap_repeat(count, body, map),
        Stmt::Break { depth } => Stmt::Break { depth: *depth },
        Stmt::Continue { depth } => Stmt::Continue { depth: *depth },
        Stmt::ExprStmt(e) => Stmt::ExprStmt(remap_expr(e, map)),
        Stmt::Null => Stmt::Null,
    }
}

/// An `if` remaps its condition and both branches.
fn remap_if(cond: &Expr, then: &Stmt, els: Option<&Stmt>, map: &[FlatSigId]) -> Stmt {
    Stmt::If {
        cond: remap_expr(cond, map),
        then: Box::new(remap_stmt(then, map)),
        els: els.map(|e| Box::new(remap_stmt(e, map))),
    }
}

/// A case remaps its selector, every choice list, every body, and the default.
fn remap_case(
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    matching: bool,
    map: &[FlatSigId],
) -> Stmt {
    Stmt::Case {
        expr: remap_expr(expr, map),
        items: items
            .iter()
            .map(|(cs, b)| {
                (
                    cs.iter().map(|c| remap_expr(c, map)).collect(),
                    remap_stmt(b, map),
                )
            })
            .collect(),
        default: default.map(|d| Box::new(remap_stmt(d, map))),
        matching,
    }
}

/// A procedural assignment remaps both sides and keeps its nonblocking flag.
fn remap_assign(lhs: &Expr, rhs: &Expr, nba: bool, map: &[FlatSigId]) -> Stmt {
    Stmt::Assign {
        lhs: remap_expr(lhs, map),
        rhs: remap_expr(rhs, map),
        nba,
    }
}

/// A procedural continuous assignment remaps both sides.
fn remap_proc_cont_assign(lhs: &Expr, rhs: &Expr, map: &[FlatSigId]) -> Stmt {
    Stmt::ProcContAssign {
        lhs: remap_expr(lhs, map),
        rhs: remap_expr(rhs, map),
    }
}

/// `deassign` remaps its target.
fn remap_deassign(lhs: &Expr, map: &[FlatSigId]) -> Stmt {
    Stmt::Deassign {
        lhs: remap_expr(lhs, map),
    }
}

/// A delayed assignment remaps both sides and the delay expression.
fn remap_assign_delayed(
    lhs: &Expr,
    rhs: &Expr,
    delay: &Expr,
    transport: bool,
    map: &[FlatSigId],
) -> Stmt {
    Stmt::AssignDelayed {
        lhs: remap_expr(lhs, map),
        rhs: remap_expr(rhs, map),
        delay: remap_expr(delay, map),
        transport,
    }
}

/// A delay control keeps its time and remaps the delayed statement.
fn remap_delay(time_fs: u64, stmt: &Stmt, map: &[FlatSigId]) -> Stmt {
    Stmt::Delay {
        time_fs,
        stmt: Box::new(remap_stmt(stmt, map)),
    }
}

/// A wait remaps its edge list and body.
fn remap_wait(sens: &[Edge], body: &Stmt, map: &[FlatSigId]) -> Stmt {
    Stmt::Wait {
        sens: remap_edges(sens, map),
        body: Box::new(remap_stmt(body, map)),
    }
}

/// `wait until` remaps its resume condition, edge list, and timeout.
fn remap_wait_until(
    cond: Option<&Expr>,
    sens: &[Edge],
    timeout: Option<&Expr>,
    map: &[FlatSigId],
) -> Stmt {
    Stmt::WaitUntil {
        cond: cond.map(|c| remap_expr(c, map)),
        sens: remap_edges(sens, map),
        timeout: timeout.map(|t| remap_expr(t, map)),
    }
}

/// A system call remaps its name (unchanged), arguments, and shape bindings.
fn remap_syscall(name: &str, args: &[Expr], shapes: &[ShapeBind], map: &[FlatSigId]) -> Stmt {
    Stmt::SysCall {
        name: name.to_string(),
        args: args.iter().map(|a| remap_expr(a, map)).collect(),
        shapes: remap_shapes(shapes, map),
    }
}

/// A `for` loop remaps init, condition, step, and body.
fn remap_for(init: &Stmt, cond: &Expr, step: &Stmt, body: &Stmt, map: &[FlatSigId]) -> Stmt {
    Stmt::For {
        init: Box::new(remap_stmt(init, map)),
        cond: remap_expr(cond, map),
        step: Box::new(remap_stmt(step, map)),
        body: Box::new(remap_stmt(body, map)),
    }
}

/// A repeat loop remaps its count expression and body.
fn remap_repeat(count: &Expr, body: &Stmt, map: &[FlatSigId]) -> Stmt {
    Stmt::Repeat {
        count: remap_expr(count, map),
        body: Box::new(remap_stmt(body, map)),
    }
}

/// Event edges remap their signal and optional `iff` guard; kind is copied.
fn remap_edges(sens: &[Edge], map: &[FlatSigId]) -> Vec<Edge> {
    sens.iter()
        .map(|e| Edge {
            sig: map[e.sig as usize],
            kind: e.kind,
            iff: e.iff.as_ref().map(|c| remap_expr(c, map)),
        })
        .collect()
}
