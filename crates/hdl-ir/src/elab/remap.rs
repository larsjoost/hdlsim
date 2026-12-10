//! Signal-id remapping after flattening: rewrite `Expr`/`Stmt` trees from a
//! module-local signal space into the flat instance-qualified space. Split
//! out of `elab.rs` to keep it at its standards baseline; re-exported
//! unchanged.

/// Remap all signal ids in an expression through `map`.
use super::*;

fn remap_expr_n(e: &Expr, map: &[FlatSigId], names: Option<&HashMap<String, FlatSigId>>) -> Expr {
    match e {
        Expr::Lit(v) => Expr::Lit(v.clone()),
        Expr::Real(x) => Expr::Real(*x),
        Expr::Sig(s) => Expr::Sig(map[*s as usize]),
        Expr::Hier(path) => match names.and_then(|n| n.get(path)) {
            Some(id) => Expr::Sig(*id),
            None => Expr::Hier(path.clone()),
        },
        Expr::Bin { op, l, r } => Expr::Bin {
            op: *op,
            l: Box::new(remap_expr_n(l, map, names)),
            r: Box::new(remap_expr_n(r, map, names)),
        },
        Expr::Un { op, e } => Expr::Un {
            op: *op,
            e: Box::new(remap_expr_n(e, map, names)),
        },
        Expr::Cond { c, t, e } => Expr::Cond {
            c: Box::new(remap_expr_n(c, map, names)),
            t: Box::new(remap_expr_n(t, map, names)),
            e: Box::new(remap_expr_n(e, map, names)),
        },
        Expr::Call { name, args, shapes } => remap_call(name, args, shapes, map, names),
        Expr::Concat(parts) => {
            Expr::Concat(parts.iter().map(|p| remap_expr_n(p, map, names)).collect())
        }
        Expr::Stream { e, slice } => Expr::Stream {
            e: Box::new(remap_expr_n(e, map, names)),
            slice: *slice,
        },
        Expr::Replicate { count, e } => Expr::Replicate {
            count: Box::new(remap_expr_n(count, map, names)),
            e: Box::new(remap_expr_n(e, map, names)),
        },
        Expr::Rising(e) => Expr::Rising(Box::new(remap_expr_n(e, map, names))),
        Expr::Prev(e) => Expr::Prev(Box::new(remap_expr_n(e, map, names))),
        Expr::Falling(e) => Expr::Falling(Box::new(remap_expr_n(e, map, names))),
        Expr::ToInt(e) => Expr::ToInt(Box::new(remap_expr_n(e, map, names))),
        Expr::ToString { .. } | Expr::Resize { .. } | Expr::SigAttr { .. } => {
            remap_struct(e, map, names)
        }
        Expr::Signed(e) => Expr::Signed(Box::new(remap_expr_n(e, map, names))),
        Expr::Sel { e, msb, lsb } => remap_sel(e, msb, lsb, map, names),
        Expr::Idx { e, i } => remap_idx(e, i, map, names),
    }
}

/// Remap with only the id map (no hierarchical-name resolution).
pub fn remap_expr(e: &Expr, map: &[FlatSigId]) -> Expr {
    remap_expr_n(e, map, None)
}

/// The struct-shaped remap arms (`to_string`, `resize`, `sig'attr`):
/// re-dispatch on the node's own shape.
fn remap_struct(e: &Expr, map: &[FlatSigId], names: Option<&HashMap<String, FlatSigId>>) -> Expr {
    match e {
        Expr::ToString {
            e,
            boolean,
            enum_lits,
        } => Expr::ToString {
            e: Box::new(remap_expr_n(e, map, names)),
            boolean: *boolean,
            enum_lits: enum_lits.clone(),
        },
        Expr::Resize { e, width, signed } => Expr::Resize {
            e: Box::new(remap_expr_n(e, map, names)),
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
fn remap_call(
    name: &str,
    args: &[Expr],
    shapes: &[ShapeBind],
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Expr {
    Expr::Call {
        name: name.to_string(),
        args: args.iter().map(|a| remap_expr_n(a, map, names)).collect(),
        shapes: remap_shapes(shapes, map, names),
    }
}

/// Shape bindings remap their range bounds; the formal name is untouched.
fn remap_shapes(
    shapes: &[ShapeBind],
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Vec<ShapeBind> {
    shapes
        .iter()
        .map(|b| ShapeBind {
            formal: b.formal,
            lo: remap_expr_n(&b.lo, map, names),
            asc: remap_expr_n(&b.asc, map, names),
            dims: b
                .dims
                .iter()
                .map(|(lo, n)| (remap_expr_n(lo, map, names), remap_expr_n(n, map, names)))
                .collect(),
            ty: b.ty.clone(),
        })
        .collect()
}

/// A bit-select remaps its base and both bounds.
fn remap_sel(
    e: &Expr,
    msb: &Expr,
    lsb: &Expr,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Expr {
    Expr::Sel {
        e: Box::new(remap_expr_n(e, map, names)),
        msb: Box::new(remap_expr_n(msb, map, names)),
        lsb: Box::new(remap_expr_n(lsb, map, names)),
    }
}

/// An indexed element remaps its base and its index.
fn remap_idx(
    e: &Expr,
    i: &Expr,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Expr {
    Expr::Idx {
        e: Box::new(remap_expr_n(e, map, names)),
        i: Box::new(remap_expr_n(i, map, names)),
    }
}

fn remap_stmt_n(s: &Stmt, map: &[FlatSigId], names: Option<&HashMap<String, FlatSigId>>) -> Stmt {
    match s {
        Stmt::Spanned { span, inner } => Stmt::Spanned {
            span: *span,
            inner: Box::new(remap_stmt_n(inner, map, names)),
        },
        Stmt::Block(ss) => Stmt::Block(ss.iter().map(|s| remap_stmt_n(s, map, names)).collect()),
        Stmt::Return(e) => Stmt::Return(Box::new(remap_expr_n(e, map, names))),
        Stmt::If { cond, then, els } => remap_if(cond, then, els.as_deref(), map, names),
        Stmt::Case {
            expr,
            items,
            default,
            matching,
        } => remap_case(expr, items, default.as_deref(), *matching, map, names),
        Stmt::Assign { lhs, rhs, nba } => remap_assign(lhs, rhs, *nba, map, names),
        Stmt::ProcContAssign { lhs, rhs } => remap_proc_cont_assign(lhs, rhs, map, names),
        Stmt::Deassign { lhs } => remap_deassign(lhs, map, names),
        Stmt::AssignDelayed {
            lhs,
            rhs,
            delay,
            transport,
        } => remap_assign_delayed(lhs, rhs, delay, *transport, map, names),
        Stmt::Delay { time_fs, stmt } => remap_delay(*time_fs, stmt, map, names),
        Stmt::Wait { sens, body } => remap_wait(sens, body, map, names),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => remap_wait_until(cond.as_ref(), sens, timeout.as_ref(), map, names),
        Stmt::SysCall { name, args, shapes } => remap_syscall(name, args, shapes, map, names),
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => remap_for(init, cond, step, body, map, names),
        Stmt::Repeat { count, body } => remap_repeat(count, body, map, names),
        Stmt::Break { depth } => Stmt::Break { depth: *depth },
        Stmt::Continue { depth } => Stmt::Continue { depth: *depth },
        Stmt::ExprStmt(e) => Stmt::ExprStmt(remap_expr_n(e, map, names)),
        Stmt::Null => Stmt::Null,
    }
}

/// Remap a statement with only the id map.
pub fn remap_stmt(s: &Stmt, map: &[FlatSigId]) -> Stmt {
    remap_stmt_n(s, map, None)
}

/// An `if` remaps its condition and both branches.
fn remap_if(
    cond: &Expr,
    then: &Stmt,
    els: Option<&Stmt>,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::If {
        cond: remap_expr_n(cond, map, names),
        then: Box::new(remap_stmt_n(then, map, names)),
        els: els.map(|e| Box::new(remap_stmt_n(e, map, names))),
    }
}

/// A case remaps its selector, every choice list, every body, and the default.
fn remap_case(
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    matching: bool,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::Case {
        expr: remap_expr_n(expr, map, names),
        items: items
            .iter()
            .map(|(cs, b)| {
                (
                    cs.iter().map(|c| remap_expr_n(c, map, names)).collect(),
                    remap_stmt_n(b, map, names),
                )
            })
            .collect(),
        default: default.map(|d| Box::new(remap_stmt_n(d, map, names))),
        matching,
    }
}

/// A procedural assignment remaps both sides and keeps its nonblocking flag.
fn remap_assign(
    lhs: &Expr,
    rhs: &Expr,
    nba: bool,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::Assign {
        lhs: remap_expr_n(lhs, map, names),
        rhs: remap_expr_n(rhs, map, names),
        nba,
    }
}

/// A procedural continuous assignment remaps both sides.
fn remap_proc_cont_assign(
    lhs: &Expr,
    rhs: &Expr,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::ProcContAssign {
        lhs: remap_expr_n(lhs, map, names),
        rhs: remap_expr_n(rhs, map, names),
    }
}

/// `deassign` remaps its target.
fn remap_deassign(
    lhs: &Expr,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::Deassign {
        lhs: remap_expr_n(lhs, map, names),
    }
}

/// A delayed assignment remaps both sides and the delay expression.
fn remap_assign_delayed(
    lhs: &Expr,
    rhs: &Expr,
    delay: &Expr,
    transport: bool,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::AssignDelayed {
        lhs: remap_expr_n(lhs, map, names),
        rhs: remap_expr_n(rhs, map, names),
        delay: remap_expr_n(delay, map, names),
        transport,
    }
}

/// A delay control keeps its time and remaps the delayed statement.
fn remap_delay(
    time_fs: u64,
    stmt: &Stmt,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::Delay {
        time_fs,
        stmt: Box::new(remap_stmt_n(stmt, map, names)),
    }
}

/// A wait remaps its edge list and body.
fn remap_wait(
    sens: &[Edge],
    body: &Stmt,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::Wait {
        sens: remap_edges(sens, map, names),
        body: Box::new(remap_stmt_n(body, map, names)),
    }
}

/// `wait until` remaps its resume condition, edge list, and timeout.
fn remap_wait_until(
    cond: Option<&Expr>,
    sens: &[Edge],
    timeout: Option<&Expr>,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::WaitUntil {
        cond: cond.map(|c| remap_expr_n(c, map, names)),
        sens: remap_edges(sens, map, names),
        timeout: timeout.map(|t| remap_expr_n(t, map, names)),
    }
}

/// A system call remaps its name (unchanged), arguments, and shape bindings.
fn remap_syscall(
    name: &str,
    args: &[Expr],
    shapes: &[ShapeBind],
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::SysCall {
        name: name.to_string(),
        args: args.iter().map(|a| remap_expr_n(a, map, names)).collect(),
        shapes: remap_shapes(shapes, map, names),
    }
}

/// A `for` loop remaps init, condition, step, and body.
fn remap_for(
    init: &Stmt,
    cond: &Expr,
    step: &Stmt,
    body: &Stmt,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::For {
        init: Box::new(remap_stmt_n(init, map, names)),
        cond: remap_expr_n(cond, map, names),
        step: Box::new(remap_stmt_n(step, map, names)),
        body: Box::new(remap_stmt_n(body, map, names)),
    }
}

/// A repeat loop remaps its count expression and body.
fn remap_repeat(
    count: &Expr,
    body: &Stmt,
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Stmt {
    Stmt::Repeat {
        count: remap_expr_n(count, map, names),
        body: Box::new(remap_stmt_n(body, map, names)),
    }
}

/// Event edges remap their signal and optional `iff` guard; kind is copied.
fn remap_edges(
    sens: &[Edge],
    map: &[FlatSigId],
    names: Option<&HashMap<String, FlatSigId>>,
) -> Vec<Edge> {
    sens.iter()
        .map(|e| Edge {
            sig: map[e.sig as usize],
            kind: e.kind,
            iff: e.iff.as_ref().map(|c| remap_expr_n(c, map, names)),
        })
        .collect()
}

/// Resolve `Expr::Hier` paths against the flat signal names (hierarchical
/// references like `dut.cnt` → the flat signal of that name). Runs once after
/// instantiation, when every instance's signals exist; the id map is the
/// identity, so only the Hier nodes change.
pub fn resolve_hier_in_flat(f: &mut Flat) {
    let names: HashMap<String, FlatSigId> = f
        .signals
        .iter()
        .enumerate()
        .map(|(i, s)| (s.name.clone(), i as FlatSigId))
        .collect();
    let identity: Vec<FlatSigId> = (0..f.signals.len()).map(|i| i as FlatSigId).collect();
    for p in &mut f.procs {
        p.body = remap_stmt_n(&p.body, &identity, Some(&names));
    }
    for a in &mut f.assigns {
        a.lhs = remap_expr_n(&a.lhs, &identity, Some(&names));
        a.rhs = remap_expr_n(&a.rhs, &identity, Some(&names));
    }
    // Function bodies live in call-frame slot space, not flat signal space
    // (see `lower_functions`) — remapping them through the identity map
    // would index out of bounds, so they are left untouched.
}
