//! Bit-precise driver range tracking for multi-driver overlap detection.

use hdl_ir::elab::Flat;
use hdl_ir::{Expr, SigId, Stmt};

pub(super) fn expr_driven_ranges(flat: &Flat, e: &Expr, out: &mut Vec<(SigId, u32, u32)>) {
    match e {
        Expr::Sig(sid) => {
            let w = super::const_mem::mem_flat_width(flat, *sid) as u32;
            out.push((*sid, 0, w));
        }
        Expr::Sel { e: inner, msb, lsb } => {
            if let Expr::Sig(sid) = inner.as_ref() {
                if let (Some(hi), Some(lo)) =
                    (super::expr::const_eval(msb), super::expr::const_eval(lsb))
                {
                    if hi >= lo && hi < u128::from(u32::MAX) {
                        out.push((*sid, lo as u32, (hi - lo + 1) as u32));
                        return;
                    }
                }
                let w = super::const_mem::mem_flat_width(flat, *sid) as u32;
                out.push((*sid, 0, w));
                return;
            }
            expr_driven_ranges(flat, inner, out);
        }
        Expr::Idx { e: inner, i } => {
            if let Expr::Sig(sid) = inner.as_ref() {
                if let Some(range) = const_idx_range(flat, *sid, i) {
                    out.push(range);
                    return;
                }
                let w = super::const_mem::mem_flat_width(flat, *sid) as u32;
                out.push((*sid, 0, w));
                return;
            }
            expr_driven_ranges(flat, inner, out);
        }
        Expr::Concat(parts) => {
            for p in parts {
                expr_driven_ranges(flat, p, out);
            }
        }
        other => {
            let mut sigs = Vec::new();
            other.collect_sigs(&mut sigs);
            for sid in sigs {
                let w = super::const_mem::mem_flat_width(flat, sid) as u32;
                out.push((sid, 0, w));
            }
        }
    }
}

fn const_idx_range(flat: &Flat, sid: SigId, i: &Expr) -> Option<(SigId, u32, u32)> {
    let idx = super::expr::const_eval(i)?;
    let sig = flat.signals.get(sid as usize)?;
    if let Some(depth) = sig.mem {
        let elem_w = sig.width.max(1) as u128;
        if idx < depth as u128 && elem_w < u128::from(u32::MAX) {
            let off = (depth as u128 - 1 - idx) * elem_w;
            if off < u128::from(u32::MAX) {
                return Some((sid, off as u32, elem_w as u32));
            }
        }
    } else if idx < u128::from(u32::MAX) {
        return Some((sid, idx as u32, 1));
    }
    None
}

pub(super) fn stmt_driven_ranges(flat: &Flat, stmt: &Stmt, out: &mut Vec<(SigId, u32, u32)>) {
    super::delayed::walk_stmt(stmt, &mut |s| match s {
        Stmt::Assign { lhs, .. }
        | Stmt::ProcContAssign { lhs, .. }
        | Stmt::Deassign { lhs }
        | Stmt::AssignDelayed { lhs, .. } => expr_driven_ranges(flat, lhs, out),
        _ => {}
    });
}

pub(super) fn ranges_overlap(a: &(SigId, u32, u32), b: &(SigId, u32, u32)) -> bool {
    a.0 == b.0 && a.1 < b.1 + b.2 && b.1 < a.1 + a.2
}
