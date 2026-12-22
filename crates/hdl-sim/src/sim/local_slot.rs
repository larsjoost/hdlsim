//! The local-slot write path shared by the subprogram runners:
//! direct, indexed, sliced, and nested record writes against a function
//! frame's slot vector (`v(i) := x`, `v(hi downto lo) := x`,
//! `rec.field(k) := x`), plus forwarding of NBA signal assignments made to a
//! signal formal (out/inout) onto the caller's actual signal.

use super::nba_merge::NbaTxn;
use super::{lhs_sig, Control, Frame, Simulator};
use hdl_ir::elab::FlatSigId;
use hdl_ir::value::{Value, VX};
use hdl_ir::{ArgMode, Expr, SigId};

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

/// The flat object a frame-slot write mirrors (`FuncIr::uplevel`): the
/// current subprogram's shadow map for `slot`. A shadow slot shares its id
/// with a frame cell the lowerer allocated for a reference to an enclosing
/// scope's object (slot ids alias the flat id space), so a write that stays
/// in the frame would die there — it must reach the flat object. `cur_fn`
/// is set on the runner paths; the statement path passes the innermost
/// `ProcCall` frame's index instead (see `uplevel_mirror_in`).
pub(super) fn uplevel_mirror(sim: &Simulator, slot: SigId) -> Option<SigId> {
    uplevel_mirror_in(sim, sim.cur_fn.get(), slot)
}

/// `uplevel_mirror` with an explicit subprogram index: the statement
/// executor's body frames don't hold `cur_fn`, so it derives the innermost
/// procedure call's index from the frame stack.
pub(super) fn uplevel_mirror_in(sim: &Simulator, fi: Option<usize>, slot: SigId) -> Option<SigId> {
    let f = &sim.flat.functions[fi?];
    f.uplevel
        .iter()
        .find(|(sh, _)| *sh == slot)
        .map(|(_, r)| *r)
}

/// The local-variable arm of the statement executor's signal assignment
/// (see `Stmt::Assign` in `stmt_exec.rs`): the root slot addresses a frame
/// cell. An uplevel shadow targets an enclosing scope's object (see
/// `FuncIr::uplevel`): a signal assignment schedules its NBA on the flat
/// object and leaves the shadow cell at its seeded value — a
/// same-activation read sees the pre-assignment value (LRM 1076 §8.4) —
/// while a variable write updates the cell and mirrors it to the flat
/// object immediately. The running subprogram is the innermost `ProcCall`
/// frame (statement-path bodies don't hold `cur_fn`).
pub(super) fn stmt_assign_local(
    sim: &mut Simulator,
    pid: u32,
    lhs: &Expr,
    rhs: &Expr,
    v: Value,
    nba: bool,
) -> Control {
    let cur_fi = sim.proc_rt[pid as usize]
        .frames
        .iter()
        .rev()
        .find_map(|f| match f {
            Frame::ProcCall { fi, .. } => Some(*fi),
            _ => None,
        });
    let mirror = match target_root(lhs) {
        Some(Expr::Sig(s)) => uplevel_mirror_in(sim, cur_fi.or_else(|| sim.cur_fn.get()), *s),
        _ => None,
    };
    if nba {
        if let Some(real) = mirror {
            sim.stmt_assign_nba(&Expr::Sig(real), rhs, v);
            return Control::Done;
        }
        // An NBA signal assignment to a signal formal (out/inout) also
        // forwards the NBA to the actual signal, so intermediate values
        // are scheduled (not just the final copy-back value).
        forward_signal_formal_nba(sim, pid, lhs, &v);
    }
    write_local_with_mirror(sim, pid, lhs, rhs, v, mirror);
    Control::Done
}

/// Take the frame off the locals stack, write `lhs` (converting against
/// the frame's type registry — not the flat signal table, see
/// `convert_for_target`), and mirror an uplevel write to the flat object
/// its shadow slot maps to (see `FuncIr::uplevel`).
fn write_local_with_mirror(
    sim: &mut Simulator,
    pid: u32,
    lhs: &Expr,
    rhs: &Expr,
    v: Value,
    mirror: Option<SigId>,
) {
    // Take locals out of the stack to avoid double-borrow, write, put back.
    let mut locals = sim
        .proc_rt
        .get_mut(pid as usize)
        .and_then(|rt| rt.locals_stack.last_mut())
        .map(std::mem::take);
    if let Some(ref mut l) = locals {
        let v = sim.convert_for_target(lhs, rhs, v.clone(), Some(l));
        assign_local_slot(sim, l, lhs, v.clone());
        if let Some(real) = mirror {
            let v = sim.convert_for_target(&Expr::Sig(real), rhs, v, None);
            sim.assign_to(&Expr::Sig(real), v, None);
        }
    }
    if let (Some(locals), Some(rt)) = (locals, sim.proc_rt.get_mut(pid as usize)) {
        if let Some(top) = rt.locals_stack.last_mut() {
            *top = locals;
        }
    }
}

/// Resolve the flat signal a formal's write forwards to: `formal_slot`
/// indexes the innermost call's formal space, and a nested call's actual
/// names the caller's formal slot (`Expr::Sig` of a slot id), so walk
/// outward while the actual names an enclosing frame's slot. Each hop's
/// intermediate formal must carry the value (`out`/`inout`). The outermost
/// call's actuals are process-level and name flat signals directly. `None`
/// when the chain ends in a non-signal actual (the copy-back path owns
/// those) — the write then stays in the frame slot.
fn resolve_forward_actual(sim: &Simulator, pid: u32, formal_slot: usize) -> Option<FlatSigId> {
    let rt = &sim.proc_rt[pid as usize];
    // ProcCall frames innermost-first. `locals_stack` is parallel to the
    // ProcCall frames (top = innermost), so frame i's own slot space is
    // `lens[i]` and its args live in frame i+1's space — the outermost
    // frame's args are process-level.
    let frames: Vec<(&Vec<ArgMode>, &Vec<Expr>)> = rt
        .frames
        .iter()
        .rev()
        .filter_map(|f| match f {
            Frame::ProcCall { modes, args, .. } => Some((modes, args)),
            _ => None,
        })
        .collect();
    if frames.is_empty() {
        return None;
    }
    let lens_rev: Vec<usize> = rt.locals_stack.iter().rev().map(|l| l.len()).collect();
    let mut slot = formal_slot;
    for (i, (modes, args)) in frames.iter().enumerate() {
        let fi = slot.saturating_sub(1);
        if !matches!(modes.get(fi), Some(ArgMode::Out | ArgMode::Inout)) {
            return None;
        }
        match args.get(fi).and_then(lhs_sig) {
            // The actual names the enclosing frame's slot — step out. Past
            // the outermost frame every id is a flat signal.
            Some(s)
                if i + 1 < frames.len()
                    && (s as usize) < lens_rev.get(i + 1).copied().unwrap_or(0) =>
            {
                slot = s as usize;
            }
            Some(s) => return Some(s),
            None => return None,
        }
    }
    None
}

/// Forward an NBA assignment made inside a procedure body to a signal formal
/// (out/inout) onto the caller's actual signal, so intermediate values are
/// scheduled (not just the final copy-back value). A mem-backed actual
/// takes the element/slice write — a whole-signal NBA of one element's value
/// would distribute it across every word.
pub(super) fn forward_signal_formal_nba(sim: &mut Simulator, pid: u32, lhs: &Expr, v: &Value) {
    let formal_slot = match target_root(lhs) {
        Some(Expr::Sig(s)) => *s as usize,
        _ => return,
    };
    let Some(sig) = resolve_forward_actual(sim, pid, formal_slot) else {
        return;
    };
    if sim.is_mem[sig as usize] {
        // Retarget the LHS root from the formal slot to the resolved flat
        // actual, concretizing indexes now — the deferred NBA applies with
        // no frame on the stack.
        let target = retarget_formal_target(sim, lhs, formal_slot, &Expr::Sig(sig));
        sim.nba
            .push(NbaTxn::NbaExpr(target, v.clone(), sim.cur_proc));
    } else {
        let w = sim.flat.signals[sig as usize].width;
        let fv = sim.sig_fit_width(v.clone(), w, sig as usize);
        sim.nba.push(NbaTxn::Nba(sig, fv, sim.cur_proc));
    }
}

/// Rewrite an assignment target rooted at a formal slot into the same
/// target rooted at the caller's actual, with every index/bound frozen to
/// its value now (a deferred NBA applies after the callee's frame is gone).
fn retarget_formal_target(sim: &Simulator, lhs: &Expr, formal_slot: usize, actual: &Expr) -> Expr {
    let mem_sig = lhs_sig(actual).filter(|&s| sim.is_mem[s as usize]);
    match lhs {
        Expr::Sig(s) if *s as usize == formal_slot => actual.clone(),
        Expr::Idx { e, i } => Expr::Idx {
            e: Box::new(retarget_formal_target(sim, e, formal_slot, actual)),
            i: Box::new(Expr::Lit(sim.eval_expr(i, None))),
        },
        Expr::Sel { e, msb, lsb } => {
            // A mirrored element window on a flat formal slot (element 'left
            // at the MSB end) is a word index on the mem-backed actual: word a
            // occupies the same flat bits [total-1-a*w .. total-(a+1)*w]
            // that mem_distribute splits.
            if let (Some(sig), Expr::Sig(s)) = (mem_sig, e.as_ref()) {
                if *s as usize == formal_slot {
                    let w = sim.flat.signals[sig as usize].width.max(1);
                    let depth = sim.flat.signals[sig as usize].mem.unwrap_or(0).max(1);
                    let total = w * depth;
                    let m = sim.eval_expr(msb, None).to_u64().unwrap_or(0) as usize;
                    let l = sim.eval_expr(lsb, None).to_u64().unwrap_or(0) as usize;
                    if m >= l && m - l + 1 == w && total > m {
                        let a = (total - 1 - m) / w;
                        return Expr::Idx {
                            e: Box::new(Expr::Sig(sig)),
                            i: Box::new(Expr::Lit(Value::from_u64(32, a as u64))),
                        };
                    }
                }
            }
            Expr::Sel {
                e: Box::new(retarget_formal_target(sim, e, formal_slot, actual)),
                msb: Box::new(Expr::Lit(sim.eval_expr(msb, None))),
                lsb: Box::new(Expr::Lit(sim.eval_expr(lsb, None))),
            }
        }
        other => other.clone(),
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
