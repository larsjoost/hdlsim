//! Checkpoint codec for `Expr` and the shared call payload (`w_call`/
//! `r_call`: name + args + shape binds, used by `Expr::Call` and
//! `Stmt::SysCall`). Tag bytes match the wire order; the operator enums
//! live in the sibling `op.rs`, the statement codec in the sibling
//! `stmt.rs`. Each variant's encoding lives in one small `w_*`/`r_*` pair
//! named after the variant, so a tag change is a one-place change and old
//! checkpoints stay loadable.

use super::*;
use hdl_ir::value::Value;
use hdl_ir::{BinOp, UnOp};

/// Write a call node's payload — name, args, then the shape binds. Shared by
/// `Expr::Call` and `Stmt::SysCall`, which differ only in their tag byte.
pub(super) fn w_call(w: &mut W, name: &str, args: &[Expr], shapes: &[ShapeBind]) {
    w.str(name);
    w.u32(args.len() as u32);
    for a in args {
        w_expr(w, a);
    }
    w.u32(shapes.len() as u32);
    for b in shapes {
        w.u32(b.formal as u32);
        w_expr(w, &b.lo);
        w_expr(w, &b.asc);
        w.u32(b.dims.len() as u32);
        for (lo, n) in &b.dims {
            w_expr(w, lo);
            w_expr(w, n);
        }
        w.str(&b.ty);
    }
}

pub(super) fn w_expr(w: &mut W, e: &Expr) {
    match e {
        Expr::Lit(v) => w_expr_lit(w, v),
        Expr::Sig(id) => w_expr_sig(w, *id),
        Expr::Bin { op, l, r } => w_expr_bin(w, *op, l, r),
        Expr::Un { op, e } => w_expr_un(w, *op, e),
        Expr::Cond { c, t, e } => w_expr_cond(w, c, t, e),
        Expr::Call { name, args, shapes } => w_expr_call(w, name, args, shapes),
        Expr::Concat(parts) => w_expr_concat(w, parts),
        Expr::Replicate { count, e } => w_expr_replicate(w, count, e),
        Expr::Stream { e, slice } => w_expr_stream(w, e, *slice),
        Expr::Sel { e, msb, lsb } => w_expr_sel(w, e, msb, lsb),
        Expr::Idx { e, i } => w_expr_idx(w, e, i),
        Expr::Rising(e) => w_expr_rising(w, e),
        Expr::Falling(e) => w_expr_falling(w, e),
        Expr::Prev(e) => w_expr_prev(w, e),
        Expr::ToInt(e) => w_expr_to_int(w, e),
        Expr::ToString {
            e,
            boolean,
            enum_lits,
        } => w_expr_to_string(w, e, *boolean, enum_lits),
        Expr::Resize { e, width, signed } => w_expr_resize(w, e, *width, *signed),
        Expr::Signed(e) => w_expr_signed(w, e),
        Expr::Real(x) => w_expr_real(w, *x),
        Expr::SigAttr { sig, attr } => w_expr_sig_attr(w, *sig, attr),
        // Resolved to Sig at elaboration — unreachable in checkpointed trees.
        Expr::Hier(_) => w_expr_lit(w, &Value::x(1)),
    }
}

fn w_expr_lit(w: &mut W, v: &Value) {
    w.u8(0);
    w.value(v);
}

fn w_expr_sig(w: &mut W, id: u32) {
    w.u8(1);
    w.u32(id);
}

fn w_expr_bin(w: &mut W, op: BinOp, l: &Expr, r: &Expr) {
    w.u8(2);
    w_binop(w, op);
    w_expr(w, l);
    w_expr(w, r);
}

fn w_expr_un(w: &mut W, op: UnOp, e: &Expr) {
    w.u8(3);
    w_unop(w, op);
    w_expr(w, e);
}

fn w_expr_cond(w: &mut W, c: &Expr, t: &Expr, e: &Expr) {
    w.u8(4);
    w_expr(w, c);
    w_expr(w, t);
    w_expr(w, e);
}

fn w_expr_call(w: &mut W, name: &str, args: &[Expr], shapes: &[ShapeBind]) {
    w.u8(5);
    w_call(w, name, args, shapes);
}

fn w_expr_concat(w: &mut W, parts: &[Expr]) {
    w.u8(6);
    w.u32(parts.len() as u32);
    for p in parts {
        w_expr(w, p);
    }
}

fn w_expr_replicate(w: &mut W, count: &Expr, e: &Expr) {
    w.u8(7);
    w_expr(w, count);
    w_expr(w, e);
}

fn w_expr_stream(w: &mut W, e: &Expr, slice: u32) {
    w.u8(19);
    w_expr(w, e);
    w.u32(slice);
}

fn w_expr_sel(w: &mut W, e: &Expr, msb: &Expr, lsb: &Expr) {
    w.u8(8);
    w_expr(w, e);
    w_expr(w, msb);
    w_expr(w, lsb);
}

fn w_expr_idx(w: &mut W, e: &Expr, i: &Expr) {
    w.u8(9);
    w_expr(w, e);
    w_expr(w, i);
}

fn w_expr_rising(w: &mut W, e: &Expr) {
    w.u8(10);
    w_expr(w, e);
}

fn w_expr_falling(w: &mut W, e: &Expr) {
    w.u8(11);
    w_expr(w, e);
}

fn w_expr_prev(w: &mut W, e: &Expr) {
    w.u8(17);
    w_expr(w, e);
}

fn w_expr_to_int(w: &mut W, e: &Expr) {
    w.u8(12);
    w_expr(w, e);
}

fn w_expr_to_string(w: &mut W, e: &Expr, boolean: bool, enum_lits: &[String]) {
    w.u8(13);
    w_expr(w, e);
    w.bool(boolean);
    w.u32(enum_lits.len() as u32);
    for l in enum_lits {
        w.str(l);
    }
}

fn w_expr_resize(w: &mut W, e: &Expr, width: usize, signed: bool) {
    w.u8(14);
    w_expr(w, e);
    w.usize(width);
    w.bool(signed);
}

fn w_expr_signed(w: &mut W, e: &Expr) {
    w.u8(15);
    w_expr(w, e);
}

fn w_expr_real(w: &mut W, x: f64) {
    w.u8(16);
    w.u64(x.to_bits());
}

fn w_expr_sig_attr(w: &mut W, sig: u32, attr: &str) {
    w.u8(18);
    w.u32(sig);
    w.str(attr);
}

/// Read a [`w_call`] payload back: name, args, shape binds.
pub(super) fn r_call(r: &mut R) -> Result<(String, Vec<Expr>, Vec<ShapeBind>), String> {
    let name = r.str()?;
    let n = r.u32()? as usize;
    if n > (1 << 20) {
        return Err("too many args".to_string());
    }
    let mut args = Vec::with_capacity(n);
    for _ in 0..n {
        args.push(r_expr(r)?);
    }
    let ns = r.u32()? as usize;
    if ns > (1 << 12) {
        return Err("too many shape binds".to_string());
    }
    let mut shapes = Vec::with_capacity(ns);
    for _ in 0..ns {
        let formal = r.u32()? as usize;
        let lo = r_expr(r)?;
        let asc = r_expr(r)?;
        let nd = r.u32()? as usize;
        let mut dims = Vec::with_capacity(nd);
        for _ in 0..nd {
            dims.push((r_expr(r)?, r_expr(r)?));
        }
        shapes.push(ShapeBind {
            formal,
            lo,
            asc,
            dims,
            ty: r.str()?,
        });
    }
    Ok((name, args, shapes))
}

pub(super) fn r_expr(r: &mut R) -> Result<Expr, String> {
    Ok(match r.u8()? {
        0 => Expr::Lit(r.value()?),
        1 => Expr::Sig(r.u32()?),
        2 => r_expr_bin(r)?,
        3 => r_expr_un(r)?,
        4 => r_expr_cond(r)?,
        5 => r_expr_call(r)?,
        6 => r_expr_concat(r)?,
        7 => r_expr_replicate(r)?,
        8 => r_expr_sel(r)?,
        9 => r_expr_idx(r)?,
        10 => Expr::Rising(Box::new(r_expr(r)?)),
        11 => Expr::Falling(Box::new(r_expr(r)?)),
        17 => Expr::Prev(Box::new(r_expr(r)?)),
        19 => r_expr_stream(r)?,
        12 => Expr::ToInt(Box::new(r_expr(r)?)),
        13 => r_expr_to_string(r)?,
        14 => r_expr_resize(r)?,
        15 => Expr::Signed(Box::new(r_expr(r)?)),
        16 => Expr::Real(f64::from_bits(r.u64()?)),
        18 => r_expr_sig_attr(r)?,
        t => return Err(format!("bad Expr tag {}", t)),
    })
}

fn r_expr_bin(r: &mut R) -> Result<Expr, String> {
    Ok(Expr::Bin {
        op: r_binop(r)?,
        l: Box::new(r_expr(r)?),
        r: Box::new(r_expr(r)?),
    })
}

fn r_expr_un(r: &mut R) -> Result<Expr, String> {
    Ok(Expr::Un {
        op: r_unop(r)?,
        e: Box::new(r_expr(r)?),
    })
}

fn r_expr_cond(r: &mut R) -> Result<Expr, String> {
    Ok(Expr::Cond {
        c: Box::new(r_expr(r)?),
        t: Box::new(r_expr(r)?),
        e: Box::new(r_expr(r)?),
    })
}

fn r_expr_call(r: &mut R) -> Result<Expr, String> {
    let (name, args, shapes) = r_call(r)?;
    Ok(Expr::Call { name, args, shapes })
}

fn r_expr_concat(r: &mut R) -> Result<Expr, String> {
    let n = r.u32()? as usize;
    if n > (1 << 20) {
        return Err("too many concat parts".to_string());
    }
    let mut parts = Vec::with_capacity(n);
    for _ in 0..n {
        parts.push(r_expr(r)?);
    }
    Ok(Expr::Concat(parts))
}

fn r_expr_replicate(r: &mut R) -> Result<Expr, String> {
    Ok(Expr::Replicate {
        count: Box::new(r_expr(r)?),
        e: Box::new(r_expr(r)?),
    })
}

fn r_expr_sel(r: &mut R) -> Result<Expr, String> {
    Ok(Expr::Sel {
        e: Box::new(r_expr(r)?),
        msb: Box::new(r_expr(r)?),
        lsb: Box::new(r_expr(r)?),
    })
}

fn r_expr_idx(r: &mut R) -> Result<Expr, String> {
    Ok(Expr::Idx {
        e: Box::new(r_expr(r)?),
        i: Box::new(r_expr(r)?),
    })
}

fn r_expr_stream(r: &mut R) -> Result<Expr, String> {
    Ok(Expr::Stream {
        e: Box::new(r_expr(r)?),
        slice: r.u32()?,
    })
}

fn r_expr_to_string(r: &mut R) -> Result<Expr, String> {
    Ok(Expr::ToString {
        e: Box::new(r_expr(r)?),
        boolean: r.bool()?,
        enum_lits: {
            let n = r.u32()? as usize;
            (0..n)
                .map(|_| r.str().map(|s| s.to_string()))
                .collect::<Result<Vec<_>, _>>()?
        },
    })
}

fn r_expr_resize(r: &mut R) -> Result<Expr, String> {
    Ok(Expr::Resize {
        e: Box::new(r_expr(r)?),
        width: r.usize()?,
        signed: r.bool()?,
    })
}

fn r_expr_sig_attr(r: &mut R) -> Result<Expr, String> {
    let sig = r.u32()?;
    let attr = match r.str()?.as_str() {
        "length" => "length",
        "high" => "high",
        "low" => "low",
        "left" => "left",
        "right" => "right",
        // Per-dimension shape reads (`dim{K}_{lo,count}`, K = 0..=3):
        // runtime answers for multi-dim formals whose actual's shape is
        // not statically known (unconstrained / generic-constrained port
        // actuals) — see `Simulator::eval_sig_attr`.
        "dim0_lo" => "dim0_lo",
        "dim0_count" => "dim0_count",
        "dim1_lo" => "dim1_lo",
        "dim1_count" => "dim1_count",
        "dim2_lo" => "dim2_lo",
        "dim2_count" => "dim2_count",
        "dim3_lo" => "dim3_lo",
        "dim3_count" => "dim3_count",
        other => return Err(format!("bad SigAttr attr {other}")),
    };
    Ok(Expr::SigAttr { sig, attr })
}
