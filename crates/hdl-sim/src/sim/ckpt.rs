//! Checkpoint/restore: serialize the full dynamic simulator state to an own
//! binary format (`HDLCKPT1`) so a simulation can be stopped, saved, and
//! resumed later (`hdlsim run --checkpoint ck.bin` / `--restore ck.bin`).
//!
//! Only dynamic state is stored; the static design (`Flat`) is re-elaborated
//! on restore and checked against a fingerprint stored in the checkpoint, so
//! restoring against a different design fails loudly instead of corrupting.
//!
//! Child module of `sim` so it can read/write the kernel's private fields.

use super::nba_merge::NbaTxn;
use super::{Ev, Frame, ProcRt, Simulator};
use hdl_ir::elab::Flat;
use hdl_ir::{Edge, EdgeKind, Expr, ShapeBind};

const MAGIC: &[u8; 8] = b"HDLCKPT1";
/// Bumped for every wire-layout change to the serialized `Expr`/IR shape
/// (10: `ShapeBind.dims` + `FormalShape.dims` — multi-dimensional
/// subprogram-formal shape binding).
/// (11: pending NBA transactions became one tagged list `NbaTxn` —
/// same-delta transaction merge.)
const FORMAT_VERSION: u32 = 11;

mod codec;
mod ir;
mod op;
mod state;

use codec::{R, W};
use ir::{r_expr, w_expr};
use op::{r_binop, r_unop, w_binop, w_unop};
pub(crate) use state::{load, save};

impl Simulator {
    /// Write the full dynamic simulator state to `path` (own binary format
    /// `HDLCKPT1`) — checkpoint/restore, see [`Simulator::restore_checkpoint`].
    pub fn save_checkpoint(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path, self.save_checkpoint_bytes())
    }

    /// In-memory checkpoint (reverse debug history, tests): same format as
    /// [`Simulator::save_checkpoint`], returned as bytes.
    pub fn save_checkpoint_bytes(&mut self) -> Vec<u8> {
        // A checkpoint is meant to be resumed: a hard `--max-time` stop sets
        // `stopped`, which would make the restored run exit immediately.
        // (`finished` via $finish is kept — that state is genuinely terminal.)
        self.stopped = false;
        let mut buf = Vec::new();
        save(self, &mut buf);
        buf
    }

    /// Rebuild a simulator from `flat` plus a checkpoint written by
    /// [`Simulator::save_checkpoint`]. The re-elaborated design must match the
    /// checkpointed one (fingerprint check) or this returns an error.
    pub fn restore_checkpoint(flat: Flat, path: &std::path::Path) -> Result<Simulator, String> {
        let bytes =
            std::fs::read(path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
        Simulator::restore_checkpoint_bytes(flat, &bytes)
    }

    /// In-memory restore: see [`Simulator::restore_checkpoint`].
    pub fn restore_checkpoint_bytes(flat: Flat, bytes: &[u8]) -> Result<Simulator, String> {
        load(flat, bytes)
    }
}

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

// ---- Expr / Stmt / Frame --------------------------------------------------------

fn w_frame(w: &mut W, f: &Frame) {
    match f {
        Frame::Block { list, pc } => {
            w.u8(0);
            w.u32(*list);
            w.u32(*pc);
        }
        Frame::ForIter {
            cond,
            step,
            body,
            after_body,
        } => {
            w.u8(1);
            w_expr(w, cond);
            w.u32(*step);
            w.u32(*body);
            w.bool(*after_body);
        }
        Frame::RepeatIter {
            remaining,
            body,
            after_body,
        } => {
            w.u8(2);
            w.i64(*remaining);
            w.u32(*body);
            w.bool(*after_body);
        }
        Frame::WaitUntilCheck { .. } => w_frame_wait_until_check(w, f),
        Frame::ProcCall { .. } => {
            // ProcCall frames are not checkpointed (wait-in-procedure is a
            // runtime-only feature); serialize as a no-op block.
            w.u8(4);
        }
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

fn r_frame(r: &mut R, max_list: u32) -> Result<Frame, String> {
    // Frame list ids index the statement arena, rebuilt identically from
    // `flat`; reject ids outside it instead of indexing blind.
    let check = |id: u32| -> Result<u32, String> {
        if id >= max_list {
            return Err("frame references unknown statement list".to_string());
        }
        Ok(id)
    };
    Ok(match r.u8()? {
        0 => Frame::Block {
            list: check(r.u32()?)?,
            pc: r.u32()?,
        },
        1 => Frame::ForIter {
            cond: r_expr(r)?,
            step: check(r.u32()?)?,
            body: check(r.u32()?)?,
            after_body: r.bool()?,
        },
        2 => Frame::RepeatIter {
            remaining: r.i64()?,
            body: check(r.u32()?)?,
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
        4 => {
            // ProcCall: not deserialized — return a Null-like Block that
            // will be popped immediately.
            return Err("ProcCall frames not supported in checkpoints".to_string());
        }
        t => return Err(format!("bad Frame tag {}", t)),
    })
}

/// An optional driver proc id — the common trailing field of the
/// transaction events (`w_ev`, `save_run_queues`).
fn w_opt_u32(w: &mut W, v: Option<u32>) {
    w.bool(v.is_some());
    if let Some(x) = v {
        w.u32(x);
    }
}
fn r_opt_u32(r: &mut R) -> Result<Option<u32>, String> {
    Ok(if r.bool()? { Some(r.u32()?) } else { None })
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
            w_opt_u32(w, *drv);
        }
        Ev::NbaExpr(lhs, v, drv) => {
            w.u8(2);
            w_expr(w, lhs);
            w.value(v);
            w_opt_u32(w, *drv);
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
        1 => Ok(Ev::Nba(r.u32()?, r.value()?, r_opt_u32(r)?)),
        2 => Ok(Ev::NbaExpr(r_expr(r)?, r.value()?, r_opt_u32(r)?)),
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
    use hdl_ir::value::Value;
    use hdl_ir::{BinOp, UnOp};
    use std::collections::HashMap;

    fn roundtrip_expr(e: &Expr) -> Expr {
        let mut buf = Vec::new();
        w_expr(&mut W { buf: &mut buf }, e);
        let mut r = R { buf: &buf, pos: 0 };
        r_expr(&mut r).unwrap()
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
                    dims: Vec::new(),
                    ty: String::new(),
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
                enum_lits: Vec::new(),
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
    fn frame_roundtrip() {
        let frames = vec![
            Frame::Block { list: 3, pc: 1 },
            Frame::ForIter {
                cond: Expr::Sig(0),
                step: 1,
                body: 2,
                after_body: true,
            },
            Frame::RepeatIter {
                remaining: 5,
                body: 4,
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
            let back = r_frame(&mut r, 10).unwrap();
            assert_eq!(format!("{:?}", back), format!("{:?}", f));
        }
    }

    /// A frame list id outside the rebuilt arena is rejected, not indexed.
    #[test]
    fn frame_rejects_unknown_list_id() {
        let encode = || {
            let mut buf = Vec::new();
            let mut w = W { buf: &mut buf };
            w_frame(&mut w, &Frame::Block { list: 7, pc: 0 });
            buf
        };
        let mut r = R {
            buf: &encode(),
            pos: 0,
        };
        assert!(r_frame(&mut r, 4).is_err());
        let mut r = R {
            buf: &encode(),
            pos: 0,
        };
        assert!(r_frame(&mut r, 8).is_ok());
    }

    fn empty_flat() -> Flat {
        Flat {
            elem_dims: HashMap::new(),
            index_enums: HashMap::new(),
            proc_dyn_locals: Vec::new(),
            signals: Vec::new(),
            procs: Vec::new(),
            assigns: Vec::new(),
            functions: Vec::new(),
            scopes: Vec::new(),
            top_scope: 0,
            time_precision_fs: 1_000_000,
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
