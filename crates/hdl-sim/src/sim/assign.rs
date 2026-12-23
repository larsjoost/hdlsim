//! Assignment execution: writing a value to an assign target — a whole
//! signal, a memory word, a bit, or a slice — plus the continuous-assign
//! fixpoint sweep's target machinery and the memory-grow RSS guard.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/probe.rs`.

use super::value_util::clamp_slice_bounds;
use super::Simulator;
use hdl_ir::elab::FlatSigId;
use hdl_ir::{BinOp, Expr, ShapeBind, UnOp, Value};

/// Which operands of a binary op are context-determined (re-extended to the
/// assignment context width) vs self-determined (LRM 11.6, Table 11-21):
/// shifts/rotates take the left operand's width, so the amount is
/// self-determined; arithmetic and bitwise ops are context-determined on
/// both sides; comparisons and logical ops are self-determined (1-bit
/// result).
fn ctx_operand_arms(op: BinOp) -> (bool, bool) {
    if matches!(
        op,
        BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
    ) {
        (true, false)
    } else if matches!(
        op,
        BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Div
            | BinOp::Mod
            | BinOp::Rem
            | BinOp::Pow
            | BinOp::BAnd
            | BinOp::BOr
            | BinOp::BXor
            | BinOp::BNand
            | BinOp::BNor
            | BinOp::BXnor
    ) {
        (true, true)
    } else {
        (false, false)
    }
}

impl Simulator {
    /// Wake processes sensitive to a memory (array) signal after an element
    /// write. Memory words live in `mems`, not `vals`, so element writes
    /// bypass `set_sig` — but a VHDL event on any element is still an event
    /// on the signal (LRM 1076.4 sensitivity sets use the longest static
    /// prefix), so a process parked on the array must wake. Only a value
    /// change wakes, matching the scalar path.
    pub(super) fn wake_mem_watchers(&mut self, sig: usize, a: usize, old_elem: Value) {
        let new_elem = self.mems[sig][a].clone();
        if old_elem != new_elem {
            self.schedule_sensitive(sig as FlatSigId, old_elem.bit(0), new_elem.bit(0));
        }
    }

    /// Whole-signal update from every path that assigns a bare signal id
    /// (continuous assigns, NBA region, time-wheel events): memory-backed
    /// signals distribute across their words, plain signals take the flat
    /// value. All whole-array semantics live here so the paths cannot
    /// diverge.
    pub(super) fn apply_whole_assign(&mut self, sig: FlatSigId, v: Value) -> bool {
        if self.is_mem[sig as usize] {
            self.mem_distribute(sig as usize, v)
        } else {
            let w = self.flat.signals[sig as usize].width.max(1);
            let v = self.sig_fit_width(v, w, sig as usize);
            // A procedural/NBA write to a resolved-subtype signal is one
            // more driver: record it, re-resolve over all drivers through
            // the user resolution function, and install the result (via
            // `set_sig_force` — this write IS the resolution, not a driver).
            if let Some(rf) = self.flat.signals[sig as usize].res_fn.clone() {
                self.proc_driver[sig as usize] = Some(v.clone());
                let resolved = self.resolve_with_user_fn(sig as usize, &rf).unwrap_or(v);
                return self.set_sig_force(sig, resolved);
            }
            self.set_sig(sig, v)
        }
    }

    // ---- assignment targets -------------------------------------------------------------

    fn assign_base_value(&self, sig: FlatSigId) -> Value {
        if self.flat.signals[sig as usize].res_fn.is_some() {
            self.proc_driver[sig as usize]
                .clone()
                .unwrap_or_else(|| self.vals[sig as usize].clone())
        } else {
            self.vals[sig as usize].clone()
        }
    }

    /// Concretize a call target: the shape binds' lo/asc and a `$const_idx`
    /// index/width evaluate now (they index the target), other arguments recurse.
    pub(super) fn concretize_call(
        &mut self,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
    ) -> Expr {
        let args = args
            .iter()
            .enumerate()
            .map(|(i, a)| {
                if name == hdl_ir::internal_names::FUNC_CONST_IDX && i > 0 {
                    Expr::Lit(self.eval_expr(a, None))
                } else {
                    self.concretize_target(a)
                }
            })
            .collect();
        Expr::Call {
            name: name.to_string(),
            args,
            shapes: shapes
                .iter()
                .map(|b| ShapeBind {
                    formal: b.formal,
                    lo: self.concretize_target(&b.lo),
                    asc: self.concretize_target(&b.asc),
                    dims: b
                        .dims
                        .iter()
                        .map(|(lo, n)| (self.concretize_target(lo), self.concretize_target(n)))
                        .collect(),
                    ty: b.ty.clone(),
                })
                .collect(),
        }
    }

    /// Assign `v` to the target of `lhs`. Returns true if a signal changed.
    pub(super) fn assign_to(&mut self, lhs: &Expr, v: Value, locals: Option<&Vec<Value>>) -> bool {
        // The `lhs` tree is not always flat-owned: the fixpoint clones it per
        // sweep (`fix_eval_assign`) and the NBA region stores concretized
        // clones (`Ev::NbaExpr`), and a dropped clone's address can be
        // recycled by a later tree — a pointer-keyed cache entry from the
        // recycled address would then serve the wrong code/flags. Only the
        // target-resolution subtrees (indices, bounds) are evaluated here
        // (the RHS value arrives already computed), so walk them uncached.
        let saved_stable = self.stable_trees.replace(false);
        let saved_memo = self.expr_memo.replace(false);
        let r = match lhs {
            Expr::Sig(s) => {
                let sig = *s as FlatSigId;
                // Whole-array assign (`arr <= arr_port`): distribute the
                // value across the memory words instead of dropping it.
                self.apply_whole_assign(sig, v)
            }
            Expr::Idx { e, i } => self.assign_indexed(e, i, v, locals),
            Expr::Sel { e, msb, lsb } => self.assign_slice(e, msb, lsb, v, locals),
            Expr::Concat(parts) => self.assign_concat(parts, v, locals),
            // `$const_idx(base, i, w)` — an element of an indexed row of a
            // two-level array whose dims come from the type chain
            // (`stage_array(0)(2) <= v`): the element is the MSB-first
            // window `[total-(i+1)*w, total-i*w-1]` of the base span —
            // the same window `eval_const_idx` reads — so it is a slice
            // write with constant bounds (a memory-row base routes to the
            // mem-slice write in `assign_slice`).
            Expr::Call { name, args, .. } if name == hdl_ir::internal_names::FUNC_CONST_IDX => {
                let Some((hi, lo)) = self.const_idx_window(args, locals) else {
                    return false;
                };
                let b = &args[0];
                let msb = Expr::Lit(Value::from_u64(32, hi as u64));
                let lsb = Expr::Lit(Value::from_u64(32, lo as u64));
                self.assign_slice(b, &msb, &lsb, v, locals)
            }
            _ => false,
        };
        self.stable_trees.set(saved_stable);
        self.expr_memo.set(saved_memo);
        r
    }

    /// `sig(i) <= v`: a memory word write for memories, a bit write
    /// otherwise.
    fn assign_indexed(
        &mut self,
        e: &Expr,
        i: &Expr,
        v: Value,
        locals: Option<&Vec<Value>>,
    ) -> bool {
        let addr = self.eval_expr(i, locals);
        let Some(a) = addr.to_u64() else { return false };
        // An element of a slice base (`rec.field(k)`): the index is a bit
        // position within the span's value (bit 0 = its LSB end), so shift
        // it by the span's low bound and write the base.
        if let Expr::Sel { e: inner, msb, lsb } = e {
            let (_, il) = self.slice_bounds(msb, lsb, locals);
            let abs = Expr::Lit(Value::from_u64(32, (il + a as usize) as u64));
            return self.assign_indexed(inner, &abs, v, locals);
        }
        match e {
            Expr::Sig(s) if self.is_mem[*s as usize] => self.assign_mem_word(*s as usize, a, v),
            _ => {
                // Bit write.
                let sig = match e {
                    Expr::Sig(s) => *s as FlatSigId,
                    _ => return false,
                };
                let mut cur = self.assign_base_value(sig);
                cur.set_bit(a as usize, v.bit(0));
                self.apply_whole_assign(sig, cur)
            }
        }
    }

    /// Evaluated (msb, lsb) of a slice's bound expressions, clamped to
    /// usize the same way every write path reads dynamic bounds.
    fn slice_bounds(&self, msb: &Expr, lsb: &Expr, locals: Option<&Vec<Value>>) -> (usize, usize) {
        let m = self.eval_expr(msb, locals).to_u64().unwrap_or(0);
        let l = self.eval_expr(lsb, locals).to_u64().unwrap_or(0);
        (m as usize, l as usize)
    }

    /// Absolute `(msb, lsb)` of the element window a
    /// `$const_idx(base, i, w)` lvalue addresses: the MSB-first window
    /// `[total-(i+1)*w, total-i*w-1]` of the base span — the same window
    /// `eval_const_idx` reads. `None` when the index or width does not
    /// fold, is zero, or the index is out of range. The base is
    /// `args[0]`.
    fn const_idx_window(
        &self,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
    ) -> Option<(usize, usize)> {
        let [_, i, w] = args else { return None };
        let idx = self.eval_expr(i, locals).to_u64()?;
        let ew = self.eval_expr(w, locals).to_u64()?;
        let (ew, idx) = (ew as usize, idx as usize);
        if ew == 0 {
            return None;
        }
        let total = self.expr_width(&args[0], locals);
        if total < (idx + 1) * ew {
            return None;
        }
        Some((total - idx * ew - 1, total - (idx + 1) * ew))
    }

    /// `Sel($const_idx(base, i, w), msb..lsb) <= v` — a field write into
    /// a runtime-indexed element of a flat composite variable: resolve
    /// the element window like the whole-lvalue arm in
    /// [`Self::assign_to`], shift the field bounds into the base span,
    /// and write the base.
    fn assign_const_idx_slice(
        &mut self,
        args: &[Expr],
        msb: &Expr,
        lsb: &Expr,
        v: Value,
        locals: Option<&Vec<Value>>,
    ) -> bool {
        let Some((_, lo)) = self.const_idx_window(args, locals) else {
            return false;
        };
        let b = &args[0];
        let (om, ol) = self.slice_bounds(msb, lsb, locals);
        let shift = |x: usize| Expr::Lit(Value::from_u64(32, (lo + x) as u64));
        self.assign_slice(b, &shift(om), &shift(ol), v, locals)
    }

    /// `sig(msb downto lsb) <= v`: a memory word slice (`arr(i).field`)
    /// or a signal slice.
    fn assign_slice(
        &mut self,
        e: &Expr,
        msb: &Expr,
        lsb: &Expr,
        v: Value,
        locals: Option<&Vec<Value>>,
    ) -> bool {
        // A nested slice base (`rec.field(a to b)`): the outer bounds index
        // the base span's value (bit 0 = its LSB end), so shift them into
        // absolute positions and write the base.
        if let Expr::Sel {
            e: inner,
            msb: im,
            lsb: il,
        } = e
        {
            let (_, il) = self.slice_bounds(im, il, locals);
            let (om, ol) = self.slice_bounds(msb, lsb, locals);
            let shift = |x: usize| Expr::Lit(Value::from_u64(32, (il + x) as u64));
            return self.assign_slice(inner, &shift(om), &shift(ol), v, locals);
        }
        // A `$const_idx` base (`arr(i).field <= v` on a runtime-indexed
        // element): shift the field bounds into the base span.
        if let Expr::Call { name, args, .. } = e {
            if name == hdl_ir::internal_names::FUNC_CONST_IDX {
                return self.assign_const_idx_slice(args, msb, lsb, v, locals);
            }
        }
        let (msb, lsb) = self.slice_bounds(msb, lsb, locals);
        // `arr(i).field <= v` — slice write into a memory element.
        if let Expr::Idx { e: ie, i } = e {
            if let Expr::Sig(s) = &**ie {
                if self.is_mem[*s as usize] {
                    let Some(a) = self.eval_expr(i, locals).to_u64() else {
                        return false;
                    };
                    return self.assign_mem_slice(*s as usize, a, msb, lsb, v);
                }
            }
            return false;
        }
        let sig = match e {
            Expr::Sig(s) => *s as FlatSigId,
            _ => return false,
        };
        let len = self.vals[sig as usize].width();
        // Clamp exactly like the merge's range classification
        // (`clamp_slice_bounds`), so a bound shape the standard path
        // drops is never folded either.
        let Some((msb, lsb)) = clamp_slice_bounds(msb, lsb, len) else {
            return false;
        };
        // A mem-backed base's home is the words (the mirror may be stale
        // after element writes): write through the words.
        if self.is_mem[sig as usize] {
            return self.assign_slice_mem(sig as usize, msb, lsb, v);
        }
        let mut cur = self.assign_base_value(sig);
        let v = v.resize(msb - lsb + 1);
        for j in 0..=(msb - lsb) {
            cur.set_bit(lsb + j, v.bit(j));
        }
        self.apply_whole_assign(sig, cur)
    }

    /// The mem-backed arm of [`Self::assign_slice`]: build the image from
    /// the words, write the window, then redistribute the covered words —
    /// the mirror write alone would leave the words stale and the write
    /// invisible to every element read. Only a whole-word-aligned window
    /// tiles into words; anything else keeps the mirror-only write.
    fn assign_slice_mem(&mut self, sig: usize, msb: usize, lsb: usize, v: Value) -> bool {
        let ew = self.flat.signals[sig].width.max(1);
        let mut cur = self.mem_flat(sig);
        let total = cur.width();
        if let Some((msb, lsb)) = clamp_slice_bounds(msb, lsb, total) {
            if (msb - lsb + 1) % ew == 0 {
                let v = v.resize(msb - lsb + 1);
                for j in 0..=(msb - lsb) {
                    cur.set_bit(lsb + j, v.bit(j));
                }
                let first = (total - 1 - msb) / ew;
                let last = (total - 1 - lsb) / ew;
                for k in first..=last {
                    let elem = cur.slice(total - 1 - k * ew, total - (k + 1) * ew);
                    self.assign_mem_word(sig, k as u64, elem);
                }
                return self.set_sig(sig as FlatSigId, cur);
            }
        }
        self.set_sig(sig as FlatSigId, cur)
    }

    /// `{a, b} <= v`: split v across parts; parts[0] takes the
    /// most-significant slice, matching Value::concat.
    fn assign_concat(&mut self, parts: &[Expr], v: Value, locals: Option<&Vec<Value>>) -> bool {
        let widths: Vec<usize> = parts.iter().map(|p| self.expr_width(p, locals)).collect();
        let total: usize = widths.iter().sum::<usize>().max(1);
        let mut changed = false;
        let mut hi = total; // exclusive upper bound of the remaining slice
        for (p, w) in parts.iter().zip(widths.iter()) {
            let lo = hi.saturating_sub(*w);
            let part_val = v.slice((hi - 1).min(total - 1), lo);
            changed |= self.assign_to(p, part_val, locals);
            hi = lo;
        }
        changed
    }

    // ---- assignment-context RHS evaluation ----------------------------------------------

    /// Evaluate an assignment RHS in the assignment's width context (LRM
    /// 11.4.14 / 11.6): with a concatenation LHS, `{carry, sum} = a + b`
    /// makes `a + b` a 9-bit addition whose bit 8 is the carry — the RHS is
    /// evaluated in the context of the LHS width, not at its own
    /// self-determined width. The rule applies to concatenation targets
    /// only: VHDL shares this evaluator and sizes its operations from the
    /// operands alone (no assignment context), and a concatenation
    /// assignment target is a Verilog-only shape. Reals are skipped too:
    /// real arithmetic has no integer sizing to extend.
    pub(super) fn eval_assign_rhs(
        &self,
        lhs: &Expr,
        rhs: &Expr,
        locals: Option<&Vec<Value>>,
    ) -> Value {
        if !matches!(lhs, Expr::Concat(_)) || self.expr_real(rhs, locals) {
            return self.eval_expr(rhs, locals);
        }
        // The context width is the sum of the part widths — the same widths
        // `assign_to` splits the value by, so the slices line up.
        let ctx = self.expr_width(lhs, locals);
        if ctx <= self.expr_width(rhs, locals) {
            // Nothing to widen: at or below the RHS's own self-determined
            // width the evaluation is unchanged.
            return self.eval_expr(rhs, locals);
        }
        let widened = self.widen_ctx(rhs, ctx, locals, false);
        // The widened tree is a fresh allocation per evaluation, so its node
        // addresses churn (allocator reuse can serve a later tree's node at
        // an earlier tree's address) — the same not-flat-stable class as PCA
        // clones, which the fixpoint sweep also evaluates with the memo off
        // (see sim/type_flags.rs). A pointer-keyed flag entry from a
        // recycled address would poison the classification, so the widened
        // evaluation walks uncached; the flags consulted on the flat-owned
        // `rhs` above still memoize.
        let saved_memo = self.expr_memo.replace(false);
        let saved_stable = self.stable_trees.replace(false);
        let v = self.eval_expr(&widened, locals);
        self.expr_memo.set(saved_memo);
        self.stable_trees.set(saved_stable);
        v
    }

    /// Widen a context-determined RHS tree to the assignment context width
    /// (LRM 11.6, Table 11-21): context-determined operators re-extend their
    /// operands to the context width so the operation itself computes at
    /// that width (an add's carry survives into the wide LHS), while leaves
    /// and self-determined sub-expressions keep their value and only get a
    /// value-preserving extension. `sign_ext` is set inside a `Signed`
    /// marker: its leaves must sign-extend (a zero-extend under `signed'()`
    /// would flip a negative operand's bits).
    fn widen_ctx(&self, e: &Expr, ctx: usize, locals: Option<&Vec<Value>>, sign_ext: bool) -> Expr {
        match e {
            Expr::Bin { op, l, r } => {
                let (lw, rw) = ctx_operand_arms(*op);
                Expr::Bin {
                    op: *op,
                    l: Box::new(if lw {
                        self.widen_ctx(l, ctx, locals, sign_ext)
                    } else {
                        self.keep_ctx(l, ctx, locals, sign_ext)
                    }),
                    r: Box::new(if rw {
                        self.widen_ctx(r, ctx, locals, sign_ext)
                    } else {
                        self.keep_ctx(r, ctx, locals, sign_ext)
                    }),
                }
            }
            Expr::Un { op, e } => {
                // Reductions are self-determined (1-bit result); every other
                // unary op inherits the context width through its operand.
                let inner = if matches!(
                    op,
                    UnOp::RedAnd
                        | UnOp::RedOr
                        | UnOp::RedXor
                        | UnOp::RedNand
                        | UnOp::RedNor
                        | UnOp::RedXnor
                ) {
                    self.keep_ctx(e, ctx, locals, sign_ext)
                } else {
                    self.widen_ctx(e, ctx, locals, sign_ext)
                };
                Expr::Un {
                    op: *op,
                    e: Box::new(inner),
                }
            }
            Expr::Cond { c, t, e } => Expr::Cond {
                c: Box::new(self.keep_ctx(c, ctx, locals, sign_ext)),
                t: Box::new(self.widen_ctx(t, ctx, locals, sign_ext)),
                e: Box::new(self.widen_ctx(e, ctx, locals, sign_ext)),
            },
            // The signedness marker is transparent: widen inside it, with
            // leaves sign-extending.
            Expr::Signed(inner) => Expr::Signed(Box::new(self.widen_ctx(inner, ctx, locals, true))),
            other => self.keep_ctx(other, ctx, locals, sign_ext),
        }
    }

    /// Keep a sub-expression's own value in the widened tree: extend it to
    /// the context width only when narrower, sign- or zero-extending per its
    /// own signedness (or the enclosing `signed'()` marker) — both
    /// value-preserving.
    fn keep_ctx(&self, e: &Expr, ctx: usize, locals: Option<&Vec<Value>>, sign_ext: bool) -> Expr {
        if self.expr_real(e, locals) || self.expr_width(e, locals) >= ctx {
            return e.clone();
        }
        Expr::Resize {
            e: Box::new(e.clone()),
            width: ctx,
            signed: sign_ext || self.expr_signed(e, locals),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hdl_ir::elab::{Flat, FlatSig, Scope, ScopeId};
    use hdl_ir::ir::SigKind;
    use hdl_ir::BinOp;

    /// Signals: 0/1 = 8-bit operands, 2 = 1-bit carry, 3 = 8-bit sum,
    /// 4 = 4-bit low part. All in one top-level scope.
    fn sim_with_parts() -> Simulator {
        let scope: ScopeId = 0;
        let sig = |name: &str, width: usize| FlatSig {
            name: name.to_string(),
            width,
            kind: SigKind::Wire,
            init: None,
            mem: None,
            scope,
            signed: false,
            real_ranges: Vec::new(),
            res_fn: None,
            dims: Vec::new(),
            is_vhdl: false,
            origin: hdl_ir::ir::SignalOrigin::Normal,
        };
        let flat = Flat {
            signals: vec![
                sig("aa", 8),
                sig("bb", 8),
                sig("cc", 1),
                sig("ss", 8),
                sig("ll", 4),
            ],
            scopes: vec![Scope {
                name: String::new(),
                parent: None,
            }],
            ..Flat::default()
        };
        let mut sim = Simulator::new(flat);
        sim.vals[0] = Value::from_u64(8, 100);
        sim.vals[1] = Value::from_u64(8, 55);
        sim
    }

    #[test]
    fn concat_lhs_widens_the_add_to_the_part_total() {
        let sim = sim_with_parts();
        // {cc, ss} = aa + bb — 9-bit context: 100 + 55 keeps bit 8 = 0.
        let lhs = Expr::Concat(vec![Expr::Sig(2), Expr::Sig(3)]);
        let rhs = Expr::Bin {
            op: BinOp::Add,
            l: Box::new(Expr::Sig(0)),
            r: Box::new(Expr::Sig(1)),
        };
        let v = sim.eval_assign_rhs(&lhs, &rhs, None);
        assert_eq!(v.width(), 9, "the add must evaluate at the LHS width");
        assert_eq!(v.to_u64(), Some(155));
        // 200 + 100 = 300: the carry bit (bit 8) is part of the value.
        let mut sim = sim_with_parts();
        sim.vals[0] = Value::from_u64(8, 200);
        sim.vals[1] = Value::from_u64(8, 100);
        let v = sim.eval_assign_rhs(&lhs, &rhs, None);
        assert_eq!(v.width(), 9);
        assert_eq!(v.to_u64(), Some(300));
    }

    #[test]
    fn narrow_concat_lhs_keeps_the_rhs_self_determined_width() {
        let sim = sim_with_parts();
        // {cc, ll} = aa + bb — 5-bit context is below the RHS's own 8-bit
        // self-determined size, so the add stays 8-bit.
        let lhs = Expr::Concat(vec![Expr::Sig(2), Expr::Sig(4)]);
        let rhs = Expr::Bin {
            op: BinOp::Add,
            l: Box::new(Expr::Sig(0)),
            r: Box::new(Expr::Sig(1)),
        };
        let v = sim.eval_assign_rhs(&lhs, &rhs, None);
        assert_eq!(v.width(), 8, "no widening below the RHS's own size");
        assert_eq!(v.to_u64(), Some(155));
    }

    #[test]
    fn plain_signal_lhs_is_not_widened() {
        let sim = sim_with_parts();
        // ss = aa + bb — a non-concat target keeps today's evaluation.
        let rhs = Expr::Bin {
            op: BinOp::Add,
            l: Box::new(Expr::Sig(0)),
            r: Box::new(Expr::Sig(1)),
        };
        let v = sim.eval_assign_rhs(&Expr::Sig(3), &rhs, None);
        assert_eq!(v.width(), 8);
        assert_eq!(v.to_u64(), Some(155));
    }
}
