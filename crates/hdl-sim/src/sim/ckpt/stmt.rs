//! Checkpoint codec for `Stmt`. Tag bytes match the wire order; the
//! expression codec (and the shared call payload) lives in the sibling
//! `ir.rs`. Each variant's encoding lives in one small `w_*`/`r_*` pair
//! named after the variant, so a tag change is a one-place change and old
//! checkpoints stay loadable. Pure move from `ir.rs`.

use super::ir::{r_call, w_call};
use super::*;

pub(super) fn w_stmt(w: &mut W, s: &Stmt) {
    match s {
        Stmt::Block(ss) => w_stmt_block(w, ss),
        Stmt::If { cond, then, els } => w_stmt_if(w, cond, then, els.as_deref()),
        Stmt::Case {
            expr,
            items,
            default,
            matching,
        } => w_stmt_case(w, *matching, expr, items, default.as_deref()),
        Stmt::Assign { lhs, rhs, nba } => w_stmt_assign(w, lhs, rhs, *nba),
        Stmt::AssignDelayed { lhs, rhs, delay } => w_stmt_assign_delayed(w, lhs, rhs, delay),
        Stmt::Delay { time_fs, stmt } => w_stmt_delay(w, *time_fs, stmt),
        Stmt::Wait { sens, body } => w_stmt_wait(w, sens, body),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => w_stmt_wait_until(w, cond, sens, timeout),
        Stmt::SysCall { name, args, shapes } => w_stmt_sys_call(w, name, args, shapes),
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => w_stmt_for(w, init, cond, step, body),
        Stmt::Repeat { count, body } => w_stmt_repeat(w, count, body),
        Stmt::ExprStmt(e) => w_stmt_expr(w, e),
        Stmt::Return(e) => w_stmt_return(w, e),
        Stmt::Break => w.u8(10),
        Stmt::Continue => w.u8(11),
        Stmt::Null => w.u8(12),
        Stmt::ProcContAssign { lhs, rhs } => w_stmt_proc_cont_assign(w, lhs, rhs),
        Stmt::Deassign { lhs } => w_stmt_deassign(w, lhs),
        Stmt::Spanned { span, inner } => w_stmt_spanned(w, span, inner),
    }
}

fn w_stmt_block(w: &mut W, ss: &[Stmt]) {
    w.u8(0);
    w.u32(ss.len() as u32);
    for s in ss {
        w_stmt(w, s);
    }
}

fn w_stmt_if(w: &mut W, cond: &Expr, then: &Stmt, els: Option<&Stmt>) {
    w.u8(1);
    w_expr(w, cond);
    w_stmt(w, then);
    w.bool(els.is_some());
    if let Some(e) = els {
        w_stmt(w, e);
    }
}

fn w_stmt_case(
    w: &mut W,
    matching: bool,
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
) {
    w.u8(2);
    w.bool(matching);
    w_expr(w, expr);
    w.u32(items.len() as u32);
    for (pats, body) in items {
        w.u32(pats.len() as u32);
        for p in pats {
            w_expr(w, p);
        }
        w_stmt(w, body);
    }
    w.bool(default.is_some());
    if let Some(d) = default {
        w_stmt(w, d);
    }
}

fn w_stmt_assign(w: &mut W, lhs: &Expr, rhs: &Expr, nba: bool) {
    w.u8(3);
    w_expr(w, lhs);
    w_expr(w, rhs);
    w.bool(nba);
}

fn w_stmt_assign_delayed(w: &mut W, lhs: &Expr, rhs: &Expr, delay: &Expr) {
    w.u8(15);
    w_expr(w, lhs);
    w_expr(w, rhs);
    w_expr(w, delay);
}

fn w_stmt_delay(w: &mut W, time_fs: u64, stmt: &Stmt) {
    w.u8(4);
    w.u64(time_fs);
    w_stmt(w, stmt);
}

fn w_stmt_wait(w: &mut W, sens: &[Edge], body: &Stmt) {
    w.u8(5);
    w.u32(sens.len() as u32);
    for e in sens {
        w_edge(w, e);
    }
    w_stmt(w, body);
}

fn w_stmt_wait_until(w: &mut W, cond: &Option<Expr>, sens: &[Edge], timeout: &Option<Expr>) {
    w.u8(16);
    match cond {
        Some(c) => {
            w.bool(true);
            w_expr(w, c);
        }
        None => w.bool(false),
    }
    w.u32(sens.len() as u32);
    for e in sens {
        w_edge(w, e);
    }
    match timeout {
        Some(t) => {
            w.bool(true);
            w_expr(w, t);
        }
        None => w.bool(false),
    }
}

fn w_stmt_sys_call(w: &mut W, name: &str, args: &[Expr], shapes: &[ShapeBind]) {
    w.u8(6);
    w_call(w, name, args, shapes);
}

fn w_stmt_for(w: &mut W, init: &Stmt, cond: &Expr, step: &Stmt, body: &Stmt) {
    w.u8(7);
    w_stmt(w, init);
    w_expr(w, cond);
    w_stmt(w, step);
    w_stmt(w, body);
}

fn w_stmt_repeat(w: &mut W, count: &Expr, body: &Stmt) {
    w.u8(8);
    w_expr(w, count);
    w_stmt(w, body);
}

fn w_stmt_expr(w: &mut W, e: &Expr) {
    w.u8(9);
    w_expr(w, e);
}

fn w_stmt_return(w: &mut W, e: &Expr) {
    w.u8(14);
    w_expr(w, e);
}

fn w_stmt_proc_cont_assign(w: &mut W, lhs: &Expr, rhs: &Expr) {
    w.u8(17);
    w_expr(w, lhs);
    w_expr(w, rhs);
}

fn w_stmt_deassign(w: &mut W, lhs: &Expr) {
    w.u8(18);
    w_expr(w, lhs);
}

fn w_stmt_spanned(w: &mut W, span: &Span, inner: &Stmt) {
    w.u8(13);
    w_span(w, span);
    w_stmt(w, inner);
}

pub(super) fn r_stmt(r: &mut R) -> Result<Stmt, String> {
    Ok(match r.u8()? {
        0 => r_stmt_block(r)?,
        1 => r_stmt_if(r)?,
        2 => r_stmt_case(r)?,
        3 => Stmt::Assign {
            lhs: r_expr(r)?,
            rhs: r_expr(r)?,
            nba: r.bool()?,
        },
        15 => Stmt::AssignDelayed {
            lhs: r_expr(r)?,
            rhs: r_expr(r)?,
            delay: r_expr(r)?,
        },
        4 => Stmt::Delay {
            time_fs: r.u64()?,
            stmt: Box::new(r_stmt(r)?),
        },
        5 => r_stmt_wait(r)?,
        16 => r_stmt_wait_until(r)?,
        6 => r_stmt_sys_call(r)?,
        7 => r_stmt_for(r)?,
        8 => Stmt::Repeat {
            count: r_expr(r)?,
            body: Box::new(r_stmt(r)?),
        },
        9 => Stmt::ExprStmt(r_expr(r)?),
        14 => Stmt::Return(Box::new(r_expr(r)?)),
        10 => Stmt::Break,
        11 => Stmt::Continue,
        12 => Stmt::Null,
        17 => Stmt::ProcContAssign {
            lhs: r_expr(r)?,
            rhs: r_expr(r)?,
        },
        18 => Stmt::Deassign { lhs: r_expr(r)? },
        13 => Stmt::Spanned {
            span: r_span(r)?,
            inner: Box::new(r_stmt(r)?),
        },
        t => return Err(format!("bad Stmt tag {}", t)),
    })
}

fn r_stmt_block(r: &mut R) -> Result<Stmt, String> {
    let n = r.u32()? as usize;
    if n > (1 << 20) {
        return Err("too many stmts".to_string());
    }
    let mut ss = Vec::with_capacity(n);
    for _ in 0..n {
        ss.push(r_stmt(r)?);
    }
    Ok(Stmt::Block(ss))
}

fn r_stmt_if(r: &mut R) -> Result<Stmt, String> {
    let cond = r_expr(r)?;
    let then = Box::new(r_stmt(r)?);
    let els = if r.bool()? {
        Some(Box::new(r_stmt(r)?))
    } else {
        None
    };
    Ok(Stmt::If { cond, then, els })
}

fn r_stmt_case(r: &mut R) -> Result<Stmt, String> {
    let matching = r.bool()?;
    let expr = r_expr(r)?;
    let n = r.u32()? as usize;
    if n > (1 << 20) {
        return Err("too many case items".to_string());
    }
    let mut items = Vec::with_capacity(n);
    for _ in 0..n {
        let np = r.u32()? as usize;
        if np > (1 << 16) {
            return Err("too many case pats".to_string());
        }
        let mut pats = Vec::with_capacity(np);
        for _ in 0..np {
            pats.push(r_expr(r)?);
        }
        let body = r_stmt(r)?;
        items.push((pats, body));
    }
    let default = if r.bool()? {
        Some(Box::new(r_stmt(r)?))
    } else {
        None
    };
    Ok(Stmt::Case {
        expr,
        items,
        default,
        matching,
    })
}

fn r_stmt_wait(r: &mut R) -> Result<Stmt, String> {
    let n = r.u32()? as usize;
    if n > (1 << 16) {
        return Err("too many sens edges".to_string());
    }
    let mut sens = Vec::with_capacity(n);
    for _ in 0..n {
        sens.push(r_edge(r)?);
    }
    let body = Box::new(r_stmt(r)?);
    Ok(Stmt::Wait { sens, body })
}

fn r_stmt_wait_until(r: &mut R) -> Result<Stmt, String> {
    let cond = if r.bool()? { Some(r_expr(r)?) } else { None };
    let n = r.u32()? as usize;
    if n > (1 << 16) {
        return Err("too many sens edges".to_string());
    }
    let mut sens = Vec::with_capacity(n);
    for _ in 0..n {
        sens.push(r_edge(r)?);
    }
    let timeout = if r.bool()? { Some(r_expr(r)?) } else { None };
    Ok(Stmt::WaitUntil {
        cond,
        sens,
        timeout,
    })
}

fn r_stmt_sys_call(r: &mut R) -> Result<Stmt, String> {
    let (name, args, shapes) = r_call(r)?;
    Ok(Stmt::SysCall { name, args, shapes })
}

fn r_stmt_for(r: &mut R) -> Result<Stmt, String> {
    Ok(Stmt::For {
        init: Box::new(r_stmt(r)?),
        cond: r_expr(r)?,
        step: Box::new(r_stmt(r)?),
        body: Box::new(r_stmt(r)?),
    })
}
