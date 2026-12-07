//! The local-slot write path shared by the subprogram runners:
//! direct, indexed, sliced, and nested record writes against a function
//! frame's slot vector (`v(i) := x`, `v(hi downto lo) := x`,
//! `rec.field(k) := x`).

use super::Simulator;
use hdl_ir::value::{Value, VX};
use hdl_ir::Expr;

/// Write a local slot: direct, indexed (`v(i) := x`), or sliced
/// (`v(hi downto lo) := x`), shared by `FnRunner` and `ProcRunner`.
pub(super) fn assign_local_slot(sim: &Simulator, locals: &mut Vec<Value>, lhs: &Expr, v: Value) {
    match lhs {
        Expr::Sig(s) => {
            let i = *s as usize;
            if i < locals.len() {
                let w = locals[i].width().max(1);
                // Equal width needs no repack — move the value instead of
                // resize's copy.
                locals[i] = if v.width() == w { v } else { v.resize(w) };
            }
        }
        // `v(i) := x` / `v(hi downto lo) := x` on a local slot:
        // splice the rhs bits in at the offset, growing with X.
        Expr::Idx { e, i } if matches!(&**e, Expr::Sig(_)) => {
            if let Expr::Sig(s) = &**e {
                let idx = sim.eval_expr(i, Some(locals));
                if let Some(a) = idx.to_u64() {
                    let s = *s as usize;
                    if s < locals.len() {
                        slot_splice(sim, locals, s, a as usize, v.width().max(1), &v);
                    }
                }
            }
        }
        Expr::Sel { e, msb, lsb } if matches!(&**e, Expr::Sig(_)) => {
            if let Expr::Sig(s) = &**e {
                let m = sim.eval_expr(msb, Some(locals));
                let l = sim.eval_expr(lsb, Some(locals));
                if let (Some(m), Some(l)) = (m.to_u64(), l.to_u64()) {
                    let s = *s as usize;
                    let (m, l) = (m as usize, l as usize);
                    // A null range (m < l) selects no elements: the
                    // write is a no-op, not a 1-bit splice at a
                    // wrapped offset.
                    if s < locals.len() && m >= l {
                        slot_splice(sim, locals, s, l, m - l + 1, &v);
                    }
                }
            }
        }
        // Nested base (`rec.field(k) := x` on a record local): unwind
        // the chain to the root slot and an absolute bit offset.
        Expr::Idx { .. } | Expr::Sel { .. } => {
            let Some((slot, off, w)) = local_slot_target(sim, locals, lhs, v.width().max(1)) else {
                return;
            };
            slot_splice(sim, locals, slot, off, w, &v);
        }
        _ => {}
    }
}

/// (root slot, absolute low bit, width) of a write target over a local
/// slot: a nested slice's bounds index its base span's value (bit 0 = the
/// span's LSB end), so each level shifts by the base span's low bound; an
/// element write keeps the value's width (`def_w`).
fn local_slot_target(
    sim: &Simulator,
    locals: &Vec<Value>,
    lhs: &Expr,
    def_w: usize,
) -> Option<(usize, usize, usize)> {
    match lhs {
        Expr::Sig(s) => {
            let s = *s as usize;
            (s < locals.len()).then_some((s, 0, 1))
        }
        Expr::Idx { e, i } => {
            let (slot, off, _) = local_slot_target(sim, locals, e, 1)?;
            let a = sim.eval_expr(i, Some(locals)).to_u64()? as usize;
            Some((slot, off + a, def_w))
        }
        Expr::Sel { e, msb, lsb } => {
            let (slot, off, _) = local_slot_target(sim, locals, e, 1)?;
            let mv = sim.eval_expr(msb, Some(locals));
            let lv = sim.eval_expr(lsb, Some(locals));
            let m = mv.to_u64()? as usize;
            let l = lv.to_u64()? as usize;
            // A null range (m < l) selects no elements: no write.
            if m < l {
                return None;
            }
            Some((slot, off + l, m - l + 1))
        }
        _ => None,
    }
}

/// Innermost base of an indexed/sliced target chain: the storage the
/// chain actually addresses.
pub(super) fn target_root(lhs: &Expr) -> Option<&Expr> {
    match lhs {
        Expr::Sig(_) => Some(lhs),
        Expr::Idx { e, .. } | Expr::Sel { e, .. } => target_root(e),
        _ => None,
    }
}

/// Splice `v` into local slot `s` at bit offset `off`, growing the slot
/// with X — the shared body of the indexed and sliced local writes.
fn slot_splice(sim: &Simulator, locals: &mut [Value], s: usize, off: usize, w: usize, v: &Value) {
    if off + w > (1 << 20) {
        // A splice this far outside the slot can only come from a
        // wrapped/garbage offset: growing the slot to `off + w` would
        // try to allocate a multi-gigabit value inside a single
        // evaluation, hanging the kernel with no guard to trip. Drop
        // the write and latch a report — a silent drop would corrupt
        // the design without a trace, and `&Simulator` cannot emit.
        let fndesc = sim
            .fn_stack
            .borrow()
            .last()
            .and_then(|i| sim.flat.functions.get(*i))
            .map(|f| format!(" in function '{}'", f.name))
            .unwrap_or_default();
        sim.slot_spill
            .borrow_mut()
            .get_or_insert(format!("slot {} bit offset {} (+{}){}", s, off, w, fndesc));
        return;
    }
    if locals[s].bits().len() < off + w {
        let mut bits = locals[s].bits().to_vec();
        bits.resize(off + w, VX);
        locals[s] = Value::from_bits(bits);
    }
    for b in 0..w {
        locals[s].set_bit(off + b, v.bit(b));
    }
}
