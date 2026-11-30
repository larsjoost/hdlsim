//! Memoized expression type classification for `expr_real`/`expr_signed`.
//!
//! `eval_expr` asks both predicates per `Bin` node (real-typed arithmetic,
//! signed operands), and each answer is a recursive walk of the operand
//! subtree — O(n·depth) per evaluation, re-paid on every delta cycle. Both
//! predicates are pure functions of (subtree, locals context, flat signal
//! metadata), so one walk computes both and a pointer-keyed memo caches
//! them per node.
//!
//! The memo is consulted only while [`Simulator::expr_memo`] is set, i.e.
//! while evaluating trees owned by `flat` (continuous-assign expressions in
//! the fixpoint, function bodies in `run_func`) — those live for the
//! `Simulator`'s lifetime, so their node addresses are stable. Everything
//! else churns addresses (procedure bodies clone per call, assign widening
//! allocates per evaluation, park/unpark clone Edge trees), so it walks
//! uncached. Process trees are arena-stable, but a 2026-11 experiment
//! arming the memo for them measured 6.84 → 8.3 s (four hash probes per
//! `Bin` node cost more than walking the small subtrees) and one run of
//! the umbrella self-checking testbench finished early — stale entries
//! from an untracked clone path. Keep process evaluation uncached.

use super::Simulator;
use hdl_ir::value::Value;
use hdl_ir::{BinOp, Expr, SigKind, UnOp};
use std::collections::HashMap;

/// Memo: node pointer + locals tag → (real, signed). The tag keeps
/// `Expr::Sig` contexts apart: a function frame resolves slot ids from
/// `locals` (never typed), the same node without locals resolves as a
/// flat signal.
pub(super) type FlagMemo =
    HashMap<(*const Expr, u32), (bool, bool), std::hash::BuildHasherDefault<PtrHasher>>;

/// Entry bound: pathological assign trees could pile up entries beyond
/// any useful size. At the cap the memo stops inserting instead of
/// clearing: only flat-owned (Simulator-lifetime-stable) nodes are ever
/// cached, so existing entries never go stale and clearing would only
/// force re-walks of the whole tree on the next evaluation (thrash).
const MEMO_CAP: usize = 1 << 18;

/// Multiply-shift hasher for pointer-keyed entries: one 64-bit mix, no
/// SipHash cost. The map only holds live-`flat`-tree nodes (≤ `MEMO_CAP`),
/// so a single multiply is ample collision resistance.
#[derive(Default)]
pub(super) struct PtrHasher(u64);

impl std::hash::Hasher for PtrHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn write_usize(&mut self, n: usize) {
        self.0 = (n as u64).wrapping_mul(0x9E_37_79_B9_7F_4A_7C_15);
    }
    fn write_u32(&mut self, n: u32) {
        self.0 = (self.0 ^ u64::from(n)).wrapping_mul(0x9E_37_79_B9_7F_4A_7C_15);
    }
}

impl Simulator {
    /// Whether an expression is real-typed (Verilog/VHDL `real`).
    pub(super) fn expr_real(&self, e: &Expr, locals: Option<&Vec<Value>>) -> bool {
        self.expr_flags(e, locals).0
    }

    /// Whether an expression is a signed-typed value (VHDL `signed`).
    pub(super) fn expr_signed(&self, e: &Expr, locals: Option<&Vec<Value>>) -> bool {
        self.expr_flags(e, locals).1
    }

    /// Both flags for `e`, memoized when the enclosing tree is stable
    /// (`expr_memo` — see the module docs). `pub(super)` so the evaluator
    /// can fetch real+signed in ONE subtree walk per operand instead of
    /// two separate `expr_real`/`expr_signed` walks.
    #[inline]
    pub(super) fn expr_flags(&self, e: &Expr, locals: Option<&Vec<Value>>) -> (bool, bool) {
        if !self.expr_memo.get() {
            return self.compute_expr_flags(e, locals);
        }
        let key = (e as *const Expr, locals.map_or(0, |l| l.len() as u32 + 1));
        if let Some(&f) = self.expr_flags_memo.borrow().get(&key) {
            return f;
        }
        let f = self.compute_expr_flags(e, locals);
        let mut memo = self.expr_flags_memo.borrow_mut();
        if memo.len() < MEMO_CAP {
            memo.insert(key, f);
        }
        f
    }

    /// Flags of a plain signal read, inlined at the evaluator's hot sites:
    /// for `Expr::Sig` operands (the common `a + b` shape) this is one
    /// array lookup, no recursive walk.
    #[inline]
    pub(super) fn sig_flags(&self, s: u32, locals: Option<&Vec<Value>>) -> (bool, bool) {
        let i = s as usize;
        if locals.is_some_and(|l| i < l.len()) {
            return (false, false); // function/variable slots carry no type metadata
        }
        match self.flat.signals.get(i) {
            Some(sig) => (sig.kind == SigKind::Real, sig.signed),
            None => (false, false),
        }
    }

    #[inline]
    fn compute_expr_flags(&self, e: &Expr, locals: Option<&Vec<Value>>) -> (bool, bool) {
        match e {
            Expr::Real(_) => (true, false),
            Expr::Signed(e) => (self.expr_flags(e, locals).0, true),
            Expr::Sig(s) => {
                let i = *s as usize;
                if locals.is_some_and(|l| i < l.len()) {
                    return (false, false); // function/variable slots carry no type metadata
                }
                match self.flat.signals.get(i) {
                    Some(s) => (s.kind == SigKind::Real, s.signed),
                    None => (false, false),
                }
            }
            Expr::Sel { e, msb, lsb } => (self.sel_real(e, msb, lsb, locals), false),
            // Element of an array-of-real object (`arr(i)`): the object
            // registers SigKind::Real (its width is n*64 f64 cells), so a
            // runtime index into it reads an f64. Constants take the
            // value-marker path (`$const_idx` slices a real-marked blob).
            Expr::Idx { e, .. } if matches!(**e, Expr::Sig(_)) => {
                let Expr::Sig(s) = &**e else {
                    unreachable!("guarded by the matches! above")
                };
                if locals.is_some_and(|l| (*s as usize) < l.len()) {
                    return (false, false); // frame slots carry no type metadata
                }
                (
                    self.flat
                        .signals
                        .get(*s as usize)
                        .is_some_and(|sig| sig.kind == SigKind::Real),
                    false,
                )
            }
            Expr::Bin { op, l, r } => self.bin_flags(*op, l, r, locals),
            Expr::Un { op, e } => {
                let (r, s) = self.expr_flags(e, locals);
                (matches!(op, UnOp::Neg | UnOp::Pos | UnOp::Abs) && r, s)
            }
            Expr::Resize { e, signed, .. } => {
                let (r, s) = self.expr_flags(e, locals);
                (r, *signed || s)
            }
            Expr::Cond { c, t, e } => {
                let cr = self.expr_flags(c, locals).0;
                let tr = self.expr_flags(t, locals).0;
                let er = self.expr_flags(e, locals).0;
                (cr || tr || er, false)
            }
            // A streamed value keeps its operand's type flags: the chunks
            // are re-ordered, not re-typed (`{>>{e}}` folds to `e` at lower
            // time, so only `<<` reaches the IR).
            Expr::Stream { e, .. } => self.expr_flags(e, locals),
            _ => (false, false),
        }
    }

    #[inline]
    fn bin_flags(
        &self,
        op: BinOp,
        l: &Expr,
        r: &Expr,
        locals: Option<&Vec<Value>>,
    ) -> (bool, bool) {
        let (lr, ls) = self.expr_flags(l, locals);
        let (rr, rs) = self.expr_flags(r, locals);
        // Only arithmetic propagates realness; comparisons/logical ops
        // yield 1-bit results even on real operands. Shifts/rotates
        // preserve the operand's signedness (the amount is just a count);
        // other binops need both sides signed.
        let real = matches!(
            op,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod
        ) && (lr || rr);
        let signed = if matches!(
            op,
            BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
        ) {
            ls
        } else {
            ls && rs
        };
        (real, signed)
    }

    /// Record-field select on a real-typed field (`r.re`): decode the
    /// slice as IEEE-754 instead of an integer bit pattern. Constant
    /// bounds only — the lowerer emits literals for record fields.
    fn sel_real(&self, e: &Expr, msb: &Expr, lsb: &Expr, locals: Option<&Vec<Value>>) -> bool {
        let (Expr::Sig(s), Some(m), Some(l)) = (
            e,
            self.const_bound(msb, locals),
            self.const_bound(lsb, locals),
        ) else {
            return false;
        };
        let i = *s as usize;
        if locals.is_some_and(|lc| i < lc.len()) {
            return self.slot_sel_real(i, l, m);
        }
        self.flat
            .signals
            .get(i)
            .is_some_and(|s| s.real_ranges.iter().any(|&(lo, hi)| lo == l && hi == m))
    }

    /// Real-field select of a subprogram formal slot (`l.value` where `l`
    /// is a record formal): slots carry no type registry, so consult the
    /// executing subprogram's per-formal real ranges
    /// (`FlatFunc::arg_real_ranges`). Slot 0 is the return slot — no
    /// ranges; slots past the formals (shapes, locals) fall out as false.
    fn slot_sel_real(&self, slot: usize, lo: u32, hi: u32) -> bool {
        let Some(fi) = self.cur_fn.get() else {
            return false;
        };
        let Some(f) = self.flat.functions.get(fi) else {
            return false;
        };
        let Some(ai) = slot.checked_sub(1) else {
            return false;
        };
        f.arg_real_ranges
            .get(ai)
            .is_some_and(|rs| rs.iter().any(|&(l, h)| l == lo && h == hi))
    }

    /// Constant bound of a select (record-field bounds are literals from
    /// the lowerer); dynamic bounds conservatively report None.
    fn const_bound(&self, e: &Expr, locals: Option<&Vec<Value>>) -> Option<u32> {
        if matches!(e, Expr::Lit(_)) {
            return self.eval_expr(e, locals).to_u64().map(|v| v as u32);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Simulator;
    use hdl_ir::elab::{Flat, FlatSig};

    fn sim_with(signals: &[(usize, bool)]) -> Simulator {
        let flat = Flat {
            signals: signals
                .iter()
                .map(|(w, sgn)| FlatSig {
                    name: "s".to_string(),
                    width: *w,
                    kind: SigKind::Wire,
                    init: None,
                    mem: None,
                    scope: 0,
                    signed: *sgn,
                    real_ranges: Vec::new(),
                })
                .collect(),
            procs: Vec::new(),
            assigns: Vec::new(),
            functions: Vec::new(),
            scopes: Vec::new(),
            top_scope: 0,
        };
        Simulator::new(flat)
    }

    #[test]
    fn stream_inherits_operand_signedness_memoized() {
        let sim = sim_with(&[(8, true)]);
        sim.expr_memo.set(true); // the assign-fixpoint context
        let e = Expr::Stream {
            e: Box::new(Expr::Sig(0)),
            slice: 2,
        };
        // First call computes + caches; the second must hit the memo and
        // return the same classification (the flat-owned tree is stable).
        assert!(sim.expr_signed(&e, None));
        assert!(sim.expr_signed(&e, None));
        assert!(!sim.expr_real(&e, None));
    }

    #[test]
    fn stream_of_unsigned_operand_stays_unsigned() {
        let sim = sim_with(&[(8, false)]);
        sim.expr_memo.set(true);
        let e = Expr::Stream {
            e: Box::new(Expr::Sig(0)),
            slice: 4,
        };
        assert!(!sim.expr_signed(&e, None));
        assert!(!sim.expr_real(&e, None));
    }

    #[test]
    fn stream_walks_uncached_when_memo_off() {
        // PCA/process contexts run with expr_memo=false; the arm must
        // compute the same answer without touching the memo.
        let sim = sim_with(&[(8, true)]);
        assert!(!sim.expr_memo.get());
        let e = Expr::Stream {
            e: Box::new(Expr::Sig(0)),
            slice: 2,
        };
        assert!(sim.expr_signed(&e, None));
        assert!(sim.expr_flags_memo.borrow().is_empty());
    }
}
