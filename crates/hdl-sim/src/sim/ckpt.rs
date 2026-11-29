//! Checkpoint/restore: serialize the full dynamic simulator state to an own
//! binary format (`HDLCKPT1`) so a simulation can be stopped, saved, and
//! resumed later (`hdlsim run --checkpoint ck.bin` / `--restore ck.bin`).
//!
//! Only dynamic state is stored; the static design (`Flat`) is re-elaborated
//! on restore and checked against a fingerprint stored in the checkpoint, so
//! restoring against a different design fails loudly instead of corrupting.
//!
//! Child module of `sim` so it can read/write the kernel's private fields.

use super::{Ev, Frame, ProcRt, Simulator};
use hdl_ir::elab::Flat;
use hdl_ir::{Edge, EdgeKind, Expr, ShapeBind, Stmt};
use hdl_syntax::source::Span;

const MAGIC: &[u8; 8] = b"HDLCKPT1";
const FORMAT_VERSION: u32 = 6;

mod codec;
mod ir;
mod op;
mod state;
mod stmt;

use codec::{R, W};
use ir::{r_expr, w_expr};
use op::{r_binop, r_unop, w_binop, w_unop};
use stmt::{r_stmt, w_stmt};

pub(crate) use state::{load, save};

// ---- enum tag maps (closed enums; the compiler checks exhaustiveness) ----------

fn w_edge_kind(w: &mut W, k: EdgeKind) {
    w.u8(match k {
        EdgeKind::Pos => 0,
        EdgeKind::Neg => 1,
        EdgeKind::Any => 2,
    })
}
fn r_edge_kind(r: &mut R) -> Result<EdgeKind, String> {
    Ok(match r.u8()? {
        0 => EdgeKind::Pos,
        1 => EdgeKind::Neg,
        2 => EdgeKind::Any,
        t => return Err(format!("bad EdgeKind tag {}", t)),
    })
}

fn w_edge(w: &mut W, e: &Edge) {
    w.u32(e.sig);
    w_edge_kind(w, e.kind);
    w.bool(e.iff.is_some());
    if let Some(c) = &e.iff {
        w_expr(w, c);
    }
}
fn r_edge(r: &mut R) -> Result<Edge, String> {
    let sig = r.u32()?;
    let kind = r_edge_kind(r)?;
    let iff = if r.bool()? { Some(r_expr(r)?) } else { None };
    Ok(Edge { sig, kind, iff })
}

fn w_span(w: &mut W, s: &Span) {
    w.u32(s.file.0);
    w.u32(s.start);
    w.u32(s.end);
}
fn r_span(r: &mut R) -> Result<Span, String> {
    Ok(Span::new(
        hdl_syntax::source::FileId(r.u32()?),
        r.u32()?,
        r.u32()?,
    ))
}

// ---- Expr / Stmt / Frame --------------------------------------------------------

fn w_frame(w: &mut W, f: &Frame) {
    match f {
        Frame::Block { block, pc } => {
            w.u8(0);
            w.u32(block.len() as u32);
            for s in block {
                w_stmt(w, s);
            }
            w.usize(*pc);
        }
        Frame::ForIter {
            cond,
            step,
            body,
            after_body,
        } => {
            w.u8(1);
            w_expr(w, cond);
            w_stmt(w, step);
            w_stmt(w, body);
            w.bool(*after_body);
        }
        Frame::RepeatIter {
            remaining,
            body,
            after_body,
        } => {
            w.u8(2);
            w.i64(*remaining);
            w_stmt(w, body);
            w.bool(*after_body);
        }
        Frame::WaitUntilCheck { .. } => w_frame_wait_until_check(w, f),
    }
}

/// `Frame::WaitUntilCheck` payload: optional condition, the wait's edge
/// list, the deadline, and the timeout-generation counter.
fn w_frame_wait_until_check(w: &mut W, f: &Frame) {
    let Frame::WaitUntilCheck {
        cond,
        edges,
        deadline,
        gen,
    } = f
    else {
        return;
    };
    w.u8(3);
    match cond {
        Some(c) => {
            w.bool(true);
            w_expr(w, c);
        }
        None => w.bool(false),
    }
    w.u32(edges.len() as u32);
    for e in edges {
        w_edge(w, e);
    }
    w.u64(*deadline);
    w.u64(*gen);
}

fn r_frame(r: &mut R) -> Result<Frame, String> {
    Ok(match r.u8()? {
        0 => {
            let n = r.u32()? as usize;
            if n > (1 << 20) {
                return Err("too many frame stmts".to_string());
            }
            let mut block = Vec::with_capacity(n);
            for _ in 0..n {
                block.push(r_stmt(r)?);
            }
            Frame::Block {
                block,
                pc: r.usize()?,
            }
        }
        1 => Frame::ForIter {
            cond: r_expr(r)?,
            step: Box::new(r_stmt(r)?),
            body: Box::new(r_stmt(r)?),
            after_body: r.bool()?,
        },
        2 => Frame::RepeatIter {
            remaining: r.i64()?,
            body: Box::new(r_stmt(r)?),
            after_body: r.bool()?,
        },
        3 => {
            let cond = if r.bool()? { Some(r_expr(r)?) } else { None };
            let n = r.u32()? as usize;
            if n > (1 << 16) {
                return Err("too many wait edges".to_string());
            }
            let mut edges = Vec::with_capacity(n);
            for _ in 0..n {
                edges.push(r_edge(r)?);
            }
            Frame::WaitUntilCheck {
                cond,
                edges,
                deadline: r.u64()?,
                gen: r.u64()?,
            }
        }
        t => return Err(format!("bad Frame tag {}", t)),
    })
}

fn w_ev(w: &mut W, e: &Ev) {
    match e {
        Ev::Resume(pid) => {
            w.u8(0);
            w.u32(*pid);
        }
        Ev::Nba(sig, v, drv) => {
            w.u8(1);
            w.u32(*sig);
            w.value(v);
            w.bool(drv.is_some());
            if let Some(d) = drv {
                w.u32(*d);
            }
        }
        Ev::NbaExpr(lhs, v, drv) => {
            w.u8(2);
            w_expr(w, lhs);
            w.value(v);
            w.bool(drv.is_some());
            if let Some(d) = drv {
                w.u32(*d);
            }
        }
        Ev::WaitTimeout(pid, gen) => {
            w.u8(3);
            w.u32(*pid);
            w.u64(*gen);
        }
    }
}
fn r_ev(r: &mut R) -> Result<Ev, String> {
    match r.u8()? {
        0 => Ok(Ev::Resume(r.u32()?)),
        3 => Ok(Ev::WaitTimeout(r.u32()?, r.u64()?)),
        1 => {
            let sig = r.u32()?;
            let v = r.value()?;
            let drv = if r.bool()? { Some(r.u32()?) } else { None };
            Ok(Ev::Nba(sig, v, drv))
        }
        2 => {
            let lhs = r_expr(r)?;
            let v = r.value()?;
            let drv = if r.bool()? { Some(r.u32()?) } else { None };
            Ok(Ev::NbaExpr(lhs, v, drv))
        }
        t => Err(format!("bad Ev tag {}", t)),
    }
}

// ---- fingerprint ----------------------------------------------------------------

/// FNV-1a over the static design shape (signal names/widths/mems, proc
/// origins/kinds, function names, assign count) so a checkpoint refuses to
/// restore against a different design.
fn fingerprint(flat: &Flat) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    for s in &flat.signals {
        mix(s.name.as_bytes());
        mix(&s.width.to_le_bytes());
        mix(&[s.mem.is_some() as u8, s.signed as u8]);
    }
    for p in &flat.procs {
        mix(p.origin.as_bytes());
        mix(&[match p.kind {
            hdl_ir::ProcKind::Always => 0,
            hdl_ir::ProcKind::Initial => 1,
        }]);
    }
    for f in &flat.functions {
        mix(f.name.as_bytes());
    }
    mix(&flat.assigns.len().to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use hdl_ir::value::{Value, V1};
    use hdl_ir::{BinOp, UnOp};

    fn roundtrip_expr(e: &Expr) -> Expr {
        let mut buf = Vec::new();
        w_expr(&mut W { buf: &mut buf }, e);
        let mut r = R { buf: &buf, pos: 0 };
        r_expr(&mut r).unwrap()
    }

    fn roundtrip_stmt(s: &Stmt) -> Stmt {
        let mut buf = Vec::new();
        w_stmt(&mut W { buf: &mut buf }, s);
        let mut r = R { buf: &buf, pos: 0 };
        r_stmt(&mut r).unwrap()
    }

    #[test]
    fn expr_roundtrip_all_variants() {
        let mut cases = expr_roundtrip_cases_core();
        cases.extend(expr_roundtrip_cases_ext());
        for c in cases {
            let back = roundtrip_expr(&c);
            assert_eq!(format!("{:?}", back), format!("{:?}", c));
        }
    }

    /// First half of the `Expr` variant table for the round-trip test.
    fn expr_roundtrip_cases_core() -> Vec<Expr> {
        let sig = |i: u32| Expr::Sig(i);
        vec![
            Expr::Lit(Value::from_u64(8, 0xA5)),
            sig(3),
            Expr::Bin {
                op: BinOp::Add,
                l: Box::new(sig(1)),
                r: Box::new(Expr::Lit(Value::from_u64(8, 1))),
            },
            Expr::Un {
                op: UnOp::BNot,
                e: Box::new(sig(2)),
            },
            Expr::Cond {
                c: Box::new(sig(0)),
                t: Box::new(sig(1)),
                e: Box::new(sig(2)),
            },
            Expr::Call {
                name: "to_integer".to_string(),
                args: vec![sig(4)],
                shapes: vec![ShapeBind {
                    formal: 0,
                    lo: sig(6),
                    asc: sig(7),
                }],
            },
            Expr::Concat(vec![sig(1), sig(2)]),
            Expr::Replicate {
                count: Box::new(Expr::Lit(Value::from_u64(32, 4))),
                e: Box::new(sig(1)),
            },
        ]
    }

    /// Second half of the `Expr` variant table for the round-trip test.
    fn expr_roundtrip_cases_ext() -> Vec<Expr> {
        let sig = |i: u32| Expr::Sig(i);
        vec![
            Expr::Sel {
                e: Box::new(sig(9)),
                msb: Box::new(Expr::Lit(Value::from_u64(32, 7))),
                lsb: Box::new(Expr::Lit(Value::from_u64(32, 0))),
            },
            Expr::Idx {
                e: Box::new(sig(5)),
                i: Box::new(sig(6)),
            },
            Expr::Rising(Box::new(sig(0))),
            Expr::Falling(Box::new(sig(0))),
            Expr::ToInt(Box::new(sig(7))),
            Expr::ToString {
                e: Box::new(sig(7)),
                boolean: true,
            },
            Expr::Resize {
                e: Box::new(sig(8)),
                width: 16,
                signed: true,
            },
            Expr::Signed(Box::new(sig(8))),
        ]
    }

    #[test]
    fn stmt_roundtrip_all_variants() {
        let a = Stmt::Assign {
            lhs: Expr::Sig(1),
            rhs: Expr::Bin {
                op: BinOp::Add,
                l: Box::new(Expr::Sig(1)),
                r: Box::new(Expr::Lit(Value::from_u64(8, 1))),
            },
            nba: true,
        };
        let mut cases = stmt_roundtrip_cases_core(&a);
        cases.extend(stmt_roundtrip_cases_ext(&a));
        for c in cases {
            let back = roundtrip_stmt(&c);
            assert_eq!(format!("{:?}", back), format!("{:?}", c));
        }
    }

    /// First half of the `Stmt` variant table for the round-trip test.
    fn stmt_roundtrip_cases_core(a: &Stmt) -> Vec<Stmt> {
        vec![
            Stmt::Block(vec![a.clone(), Stmt::Break, Stmt::Continue, Stmt::Null]),
            Stmt::If {
                cond: Expr::Sig(0),
                then: Box::new(a.clone()),
                els: Some(Box::new(Stmt::Null)),
            },
            Stmt::Case {
                expr: Expr::Sig(2),
                items: vec![(
                    vec![Expr::Lit(Value {
                        bits: vec![V1],
                        real: false,
                    })],
                    a.clone(),
                )],
                default: Some(Box::new(Stmt::Null)),
                matching: false,
            },
            a.clone(),
            Stmt::AssignDelayed {
                lhs: Expr::Sig(1),
                rhs: Expr::Sig(2),
                delay: Expr::Lit(Value::from_u64(64, 5000)),
            },
            Stmt::Delay {
                time_fs: 1000,
                stmt: Box::new(a.clone()),
            },
            Stmt::Wait {
                sens: vec![Edge {
                    sig: 0,
                    kind: EdgeKind::Pos,
                    iff: None,
                }],
                body: Box::new(a.clone()),
            },
        ]
    }

    /// Second half of the `Stmt` variant table for the round-trip test.
    fn stmt_roundtrip_cases_ext(a: &Stmt) -> Vec<Stmt> {
        vec![
            Stmt::SysCall {
                name: "$display".to_string(),
                args: vec![Expr::Sig(3)],
                shapes: vec![ShapeBind {
                    formal: 0,
                    lo: Expr::Lit(Value::from_u64(32, 1)),
                    asc: Expr::Lit(Value::from_u64(32, 0)),
                }],
            },
            Stmt::For {
                init: Box::new(a.clone()),
                cond: Expr::Sig(0),
                step: Box::new(a.clone()),
                body: Box::new(a.clone()),
            },
            Stmt::Repeat {
                count: Expr::Lit(Value::from_u64(32, 3)),
                body: Box::new(a.clone()),
            },
            Stmt::ExprStmt(Expr::Sig(7)),
            Stmt::Spanned {
                span: Span::new(hdl_syntax::source::FileId(2), 10, 20),
                inner: Box::new(a.clone()),
            },
        ]
    }

    #[test]
    fn frame_roundtrip() {
        let body = Stmt::Assign {
            lhs: Expr::Sig(1),
            rhs: Expr::Lit(Value::from_u64(8, 1)),
            nba: false,
        };
        let frames = vec![
            Frame::Block {
                block: vec![body.clone()],
                pc: 1,
            },
            Frame::ForIter {
                cond: Expr::Sig(0),
                step: Box::new(body.clone()),
                body: Box::new(body.clone()),
                after_body: true,
            },
            Frame::RepeatIter {
                remaining: 5,
                body: Box::new(body.clone()),
                after_body: false,
            },
        ];
        let mut buf = Vec::new();
        {
            let mut w = W { buf: &mut buf };
            for f in &frames {
                w_frame(&mut w, f);
            }
        }
        let mut r = R { buf: &buf, pos: 0 };
        for f in &frames {
            let back = r_frame(&mut r).unwrap();
            assert_eq!(format!("{:?}", back), format!("{:?}", f));
        }
    }

    fn empty_flat() -> Flat {
        Flat {
            signals: Vec::new(),
            procs: Vec::new(),
            assigns: Vec::new(),
            functions: Vec::new(),
            scopes: Vec::new(),
            top_scope: 0,
        }
    }

    #[test]
    fn load_rejects_bad_magic_and_trailing_bytes() {
        let flat = empty_flat();
        assert!(load(flat.clone(), b"NOPE1234").is_err());
        let mut buf = Vec::new();
        save(&Simulator::new(empty_flat()), &mut buf);
        buf.push(0);
        assert!(load(flat, &buf).is_err());
    }

    #[test]
    fn empty_simulator_save_load_roundtrip() {
        let mut buf = Vec::new();
        save(&Simulator::new(empty_flat()), &mut buf);
        assert_eq!(&buf[..8], MAGIC);
        let sim = load(empty_flat(), &buf).unwrap();
        assert_eq!(sim.time(), 0);
        assert_eq!(sim.failures(), 0);
    }
}
