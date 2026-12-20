//! Capability checking: determine whether a design fits the AOT subset.

use hdl_ir::elab::Flat;
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, Stmt};

/// Check whether a design is within the AOT prototype's subset.
pub fn check_caps(flat: &Flat) -> Result<(), String> {
    for sig in &flat.signals {
        if sig.width > 128 {
            return Err(format!(
                "signal '{}' is {} bits (>128)",
                sig.name, sig.width
            ));
        }
        if sig.mem.is_some() {
            return Err(format!("signal '{}' is a memory", sig.name));
        }
    }
    // Continuous assigns: bare-signal or part-select LHS supported.
    for a in &flat.assigns {
        check_lhs(&a.lhs)?;
        check_expr(&a.rhs)?;
    }
    // Note: std-package functions (rising_edge, to_integer, …) are inlined
    // by the lowerer into dedicated Expr nodes, so flat.functions is often
    // non-empty even when no Call node remains. Actual calls are rejected
    // by check_expr's catch-all, so no blanket functions check here.
    for (i, proc) in flat.procs.iter().enumerate() {
        check_stmt(&proc.body).map_err(|r| format!("process {i}: {r}"))?;
    }
    Ok(())
}

fn check_stmt(s: &Stmt) -> Result<(), String> {
    match s {
        Stmt::Spanned { inner, .. } => check_stmt(inner),
        Stmt::Block(ss) => {
            for s in ss {
                check_stmt(s)?;
            }
            Ok(())
        }
        Stmt::Assign { lhs, rhs, .. } => {
            check_lhs(lhs)?;
            check_expr(rhs)
        }
        Stmt::If { cond, then, els } => {
            check_expr(cond)?;
            check_stmt(then)?;
            if let Some(e) = els {
                check_stmt(e)?;
            }
            Ok(())
        }
        Stmt::Case {
            expr,
            items,
            default,
            matching,
        } => check_case(expr, items, default.as_deref(), *matching),
        Stmt::Delay { stmt, .. } => check_stmt(stmt),
        Stmt::Wait { sens, body } => check_wait(sens, body),
        Stmt::Repeat { count, body } => {
            check_expr(count)?;
            check_stmt(body)
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => check_for(init, cond, step, body),
        Stmt::Break { depth } => check_loop_depth(*depth, "break"),
        Stmt::Continue { depth } => check_loop_depth(*depth, "continue"),
        Stmt::SysCall { name, args, .. } => check_syscall(name, args),
        Stmt::Null => Ok(()),
        _ => Err("unsupported statement".into()),
    }
}

fn check_loop_depth(depth: u32, keyword: &str) -> Result<(), String> {
    if depth == 0 {
        return Err(format!("{keyword} with depth 0"));
    }
    Ok(())
}

fn check_wait(sens: &[hdl_ir::Edge], body: &Stmt) -> Result<(), String> {
    for e in sens {
        if e.iff.is_some() {
            return Err("edge iff".into());
        }
    }
    check_stmt(body)
}

fn check_syscall(name: &str, args: &[Expr]) -> Result<(), String> {
    match name {
        "display" | "write" | "finish" | "error" | "fatal" | "warning" | "info" | "stop"
        | "assert" | "$env_finish" => {}
        _ => return Err(format!("syscall '{name}'")),
    }
    for a in args {
        check_expr(a)?;
    }
    Ok(())
}

/// Binary operators the AOT codegen emits. Anything else is rejected here
/// so unsupported designs fall back to the interpreter — gen_bin has no
/// safe catch-all (it previously emitted the left operand silently).
fn check_binop(op: BinOp) -> Result<(), String> {
    match op {
        BinOp::Add
        | BinOp::Sub
        | BinOp::Mul
        | BinOp::Div
        | BinOp::Mod
        | BinOp::Rem
        | BinOp::Shl
        | BinOp::Shr
        | BinOp::BAnd
        | BinOp::BOr
        | BinOp::BXor
        | BinOp::BNand
        | BinOp::BNor
        | BinOp::BXnor
        | BinOp::Eq
        | BinOp::Ne
        | BinOp::EqStrict
        | BinOp::NeStrict
        | BinOp::Lt
        | BinOp::Le
        | BinOp::Gt
        | BinOp::Ge
        | BinOp::LogAnd
        | BinOp::LogOr => Ok(()),
        _ => Err(format!("binop '{op:?}'")),
    }
}

/// Unary operators the AOT codegen emits (see check_binop for why).
fn check_unop(op: UnOp) -> Result<(), String> {
    match op {
        UnOp::Not
        | UnOp::BNot
        | UnOp::Neg
        | UnOp::Pos
        | UnOp::RedAnd
        | UnOp::RedOr
        | UnOp::RedXor
        | UnOp::RedNand
        | UnOp::RedNor
        | UnOp::RedXnor => Ok(()),
        _ => Err(format!("unop '{op:?}'")),
    }
}

fn check_expr(e: &Expr) -> Result<(), String> {
    match e {
        Expr::Lit(_) | Expr::Sig(_) => Ok(()),
        Expr::Un { op, e } => {
            check_unop(*op)?;
            check_expr(e)
        }
        Expr::Bin { op, l, r } => {
            check_binop(*op)?;
            check_expr(l)?;
            check_expr(r)
        }
        Expr::Cond { c, t, e } => {
            check_expr(c)?;
            check_expr(t)?;
            check_expr(e)
        }
        Expr::Concat(parts) => {
            for p in parts {
                check_expr(p)?;
            }
            Ok(())
        }
        Expr::Sel { e, msb, lsb } => {
            check_expr(e)?;
            check_const_expr(msb)?;
            check_const_expr(lsb)
        }
        Expr::Idx { e, i } => {
            check_expr(e)?;
            check_expr(i)
        }
        Expr::Replicate { count, e } => {
            check_const_expr(count)?;
            check_expr(e)
        }
        _ => Err("unsupported expr".into()),
    }
}

/// Check that an expression is a compile-time constant (literal or
/// constant-foldable binary/unary of literals). Required for part-select
/// indices and replication counts in AOT codegen.
fn check_const_expr(e: &Expr) -> Result<(), String> {
    match e {
        Expr::Lit(_) => Ok(()),
        Expr::Un { e, .. } => check_const_expr(e),
        Expr::Bin { l, r, .. } => {
            check_const_expr(l)?;
            check_const_expr(r)
        }
        _ => Err("non-constant index/count".into()),
    }
}

/// Check that an LHS expression is supported: bare signal, part-select,
/// bit-select, or concatenation of those.
fn check_lhs(e: &Expr) -> Result<(), String> {
    match e {
        Expr::Sig(_) => Ok(()),
        Expr::Sel { e, msb, lsb } => {
            check_lhs(e)?;
            check_const_expr(msb)?;
            check_const_expr(lsb)
        }
        Expr::Idx { e, i } => {
            check_lhs(e)?;
            check_expr(i)
        }
        Expr::Concat(parts) => {
            for p in parts {
                check_lhs(p)?;
            }
            Ok(())
        }
        _ => Err("unsupported lhs".into()),
    }
}

/// Check a For loop: no suspensions in body, all parts supported.
fn check_for(init: &Stmt, cond: &Expr, step: &Stmt, body: &Stmt) -> Result<(), String> {
    if has_suspension(body) {
        return Err("for body with suspension".into());
    }
    check_stmt(init)?;
    check_expr(cond)?;
    check_stmt(step)?;
    check_stmt(body)
}

/// Check a Case statement: constant conditions, no suspensions in bodies.
fn check_case(
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    matching: bool,
) -> Result<(), String> {
    if matching {
        return Err("matching case (case?)".into());
    }
    check_expr(expr)?;
    for (conds, body) in items {
        for c in conds {
            check_const_expr(c)?;
        }
        if has_suspension(body) {
            return Err("case body with suspension".into());
        }
        check_stmt(body)?;
    }
    if let Some(d) = default {
        if has_suspension(d) {
            return Err("case default with suspension".into());
        }
        check_stmt(d)?;
    }
    Ok(())
}

/// Does this statement tree contain a Wait or Delay (suspension point)?
pub fn has_suspension(s: &Stmt) -> bool {
    match s {
        Stmt::Spanned { inner, .. } => has_suspension(inner),
        Stmt::Block(ss) => ss.iter().any(has_suspension),
        Stmt::If { then, els, .. } => {
            has_suspension(then) || els.as_deref().is_some_and(has_suspension)
        }
        Stmt::Case { items, default, .. } => {
            items.iter().any(|(_, body)| has_suspension(body))
                || default.as_deref().is_some_and(has_suspension)
        }
        Stmt::Delay { .. } | Stmt::Wait { .. } => true,
        Stmt::Repeat { body, .. } => has_suspension(body),
        Stmt::For {
            init, step, body, ..
        } => has_suspension(init) || has_suspension(step) || has_suspension(body),
        _ => false,
    }
}
