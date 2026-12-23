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
        let len = locals.map(|l| l.len());
        if !self.expr_memo.get() {
            return self.compute_expr_flags_len(e, len);
        }
        let key = (e as *const Expr, len.map_or(0, |n| n as u32 + 1));
        if let Some(&f) = self.expr_flags_memo.borrow().get(&key) {
            return f;
        }
        let f = self.compute_expr_flags_len(e, len);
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
        self.sig_flags_len(s, locals.map(|l| l.len()))
    }

    /// [`Self::sig_flags`] by frame length — the compile-time (bytecode)
    /// form, which has no frame to borrow.
    pub(super) fn sig_flags_len(&self, s: u32, locals_len: Option<usize>) -> (bool, bool) {
        let i = s as usize;
        if locals_len.is_some_and(|n| i < n) {
            return (false, false); // function/variable slots carry no type metadata
        }
        match self.flat.signals.get(i) {
            Some(sig) => (sig.kind == SigKind::Real, sig.signed),
            None => (false, false),
        }
    }

    /// Flags of `e` for a frame of `locals_len` slots (`None` = no frame).
    /// `pub(super)` so the bytecode compiler bakes them into ops at compile
    /// time (uncached — compilation runs once per tree).
    #[inline]
    pub(super) fn compute_expr_flags_len(
        &self,
        e: &Expr,
        locals_len: Option<usize>,
    ) -> (bool, bool) {
        match e {
            Expr::Real(_) => (true, false),
            Expr::Signed(e) => (self.compute_expr_flags_len(e, locals_len).0, true),
            Expr::Sig(s) => self.sig_flags_len(*s, locals_len),
            Expr::Sel { e, msb, lsb } => (self.sel_real_len(e, msb, lsb, locals_len), false),
            // Element of an array-of-real object (`arr(i)`): the object
            // registers SigKind::Real (its width is n*64 f64 cells), so a
            // runtime index into it reads an f64. Constants take the
            // value-marker path (`$const_idx` slices a real-marked blob).
            Expr::Idx { e, .. } if matches!(**e, Expr::Sig(_)) => {
                let Expr::Sig(s) = &**e else {
                    unreachable!("guarded by the matches! above")
                };
                if locals_len.is_some_and(|n| (*s as usize) < n) {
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
            Expr::Bin { op, l, r } => self.bin_flags_len(*op, l, r, locals_len),
            Expr::Un { op, e } => {
                let (r, s) = self.compute_expr_flags_len(e, locals_len);
                (matches!(op, UnOp::Neg | UnOp::Pos | UnOp::Abs) && r, s)
            }
            Expr::Resize { e, signed, .. } => {
                let (r, s) = self.compute_expr_flags_len(e, locals_len);
                (r, *signed || s)
            }
            Expr::Cond { c, t, e } => {
                let cr = self.compute_expr_flags_len(c, locals_len).0;
                let tr = self.compute_expr_flags_len(t, locals_len).0;
                let er = self.compute_expr_flags_len(e, locals_len).0;
                (cr || tr || er, false)
            }
            // A streamed value keeps its operand's type flags: the chunks
            // are re-ordered, not re-typed (`{>>{e}}` folds to `e` at lower
            // time, so only `<<` reaches the IR).
            Expr::Stream { e, .. } => self.compute_expr_flags_len(e, locals_len),
            // A user-function call's signedness is its declared return
            // type — see `call_ret_signed`.
            Expr::Call { name, args, .. } => (false, self.call_ret_signed(name, args.len())),
            _ => (false, false),
        }
    }

    /// Whether a user-function call is signed by its declared return
    /// type: a return value crosses the frame as raw bits with no signal
    /// metadata, so without this a `signed`-returning call used as a
    /// multiply operand (`phase_code(x) * b`) folds the operand unsigned.
    /// All same-name/same-arity overloads must agree on a `signed` return
    /// for the flag to hold.
    fn call_ret_signed(&self, name: &str, nargs: usize) -> bool {
        self.funcs
            .get(&name.to_ascii_lowercase())
            .is_some_and(|cands| {
                let rets: Vec<&str> = cands
                    .iter()
                    .filter(|&&fi| self.flat.functions[fi].arity == nargs)
                    .map(|&fi| self.flat.functions[fi].ret_ty.as_str())
                    .collect();
                !rets.is_empty() && rets.iter().all(|&t| t == "signed")
            })
    }

    #[inline]
    fn bin_flags_len(
        &self,
        op: BinOp,
        l: &Expr,
        r: &Expr,
        locals_len: Option<usize>,
    ) -> (bool, bool) {
        let (lr, ls) = self.compute_expr_flags_len(l, locals_len);
        let (rr, rs) = self.compute_expr_flags_len(r, locals_len);
        // Only arithmetic propagates realness; comparisons/logical ops
        // yield 1-bit results even on real operands. Shifts/rotates
        // preserve the operand's signedness (the amount is just a count);
        // other binops need both sides signed.
        let real = matches!(
            op,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Rem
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
    /// Nested field selects (`c.re.value`) lower as a Sel chain whose
    /// bounds index the base span, so the chain resolves to the root
    /// signal and the absolute bit range before the lookup.
    pub(super) fn sel_real_len(
        &self,
        e: &Expr,
        msb: &Expr,
        lsb: &Expr,
        locals_len: Option<usize>,
    ) -> bool {
        let (m, l) = match (self.const_bound(msb), self.const_bound(lsb)) {
            (Some(m), Some(l)) => (m, l),
            _ => return false,
        };
        let Some((root, m, l)) = self.const_sel_chain(e, m, l) else {
            return false;
        };
        let Expr::Sig(s) = root else {
            return false;
        };
        let i = *s as usize;
        if locals_len.is_some_and(|n| i < n) {
            return self.slot_sel_real(i, l, m);
        }
        self.flat
            .signals
            .get(i)
            .is_some_and(|s| s.real_ranges.iter().any(|&(lo, hi)| lo == l && hi == m))
    }

    /// Root signal and absolute bit range of a constant record-field select
    /// chain: each level's bounds index its base span's value (bit 0 = the
    /// span's LSB end), so a level over a span starting at `bl` shifts by
    /// `bl`. A `$const_idx(sig, idx, w)` base contributes `idx * w`. An
    /// `Idx` over a memory-backed array signal contributes nothing: memory
    /// rows store one element per word and the signal's real_ranges are
    /// row-relative, so `arr(i).real_field` resolves to the row's own
    /// range for a constant AND a runtime index alike. An `Idx` over a
    /// non-memory signal (bit index) keeps the `idx * row_width` shift.
    /// Non-Sig-rooted chains report `None` and keep the unflagged
    /// (bit-pattern) read.
    fn const_sel_chain<'a>(&self, base: &'a Expr, m: u32, l: u32) -> Option<(&'a Expr, u32, u32)> {
        match base {
            Expr::Sig(_) => Some((base, m, l)),
            Expr::Sel {
                e: inner,
                msb: m1,
                lsb: l1,
            } => {
                let (root, _, bl) =
                    self.const_sel_chain(inner, self.const_bound(m1)?, self.const_bound(l1)?)?;
                Some((root, bl + m, bl + l))
            }
            Expr::Call { name, args, .. }
                if name == hdl_ir::internal_names::FUNC_CONST_IDX && args.len() == 3 =>
            {
                let Expr::Sig(_) = &args[0] else { return None };
                let idx = self.const_bound(&args[1])?;
                let w = self.const_bound(&args[2])?.max(1);
                Some((&args[0], idx * w + m, idx * w + l))
            }
            Expr::Idx { e, i } => {
                let Expr::Sig(s) = &**e else { return None };
                // Memory-backed array: one element per word, real_ranges
                // row-relative — the index (constant or not) does not
                // shift the field range within the word.
                if self
                    .flat
                    .signals
                    .get(*s as usize)
                    .is_some_and(|sig| sig.mem.is_some())
                {
                    return Some((&**e, m, l));
                }
                let idx = self.const_bound(i)?;
                let row_w = self
                    .flat
                    .signals
                    .get(*s as usize)
                    .map(|sig| sig.width.max(1) as u32)
                    .unwrap_or(1);
                Some((&**e, idx * row_w + m, idx * row_w + l))
            }
            _ => None,
        }
    }

    /// Real-field select of a subprogram formal slot (`l.value` where `l`
    /// is a record formal): slots carry no type registry, so consult the
    /// executing subprogram's per-formal real ranges
    /// (`FlatFunc::arg_real_ranges`). Slot 0 is the return slot — no
    /// ranges; slots past the formals (shapes, locals) fall out as false.
    /// Record-typed locals carry their own ranges
    /// (`FlatFunc::local_real_ranges`) — a field write splices raw bits
    /// into the slot, so the read needs the type knowledge here.
    fn slot_sel_real(&self, slot: usize, lo: u32, hi: u32) -> bool {
        let Some(fi) = self.cur_fn.get() else {
            return false;
        };
        let Some(f) = self.flat.functions.get(fi) else {
            return false;
        };
        if let Some(ai) = slot.checked_sub(1) {
            if f.arg_real_ranges
                .get(ai)
                .is_some_and(|rs| rs.iter().any(|&(l, h)| l == lo && h == hi))
            {
                return true;
            }
        }
        f.local_real_ranges
            .iter()
            .any(|(id, rs)| *id as usize == slot && rs.iter().any(|&(l, h)| l == lo && h == hi))
    }

    /// Constant bound of a select (record-field bounds are literals from
    /// the lowerer); dynamic bounds conservatively report None. Reads the
    /// literal directly — `eval_expr(Lit)` is just a clone, and this must
    /// not re-enter the evaluator (the bytecode runner holds the value
    /// stack while ops run).
    fn const_bound(&self, e: &Expr) -> Option<u32> {
        if let Expr::Lit(v) = e {
            return v.to_u64().map(|x| x as u32);
        }
        // Constant arithmetic bounds: array element slices lower as
        // width-index expressions (`w - 1 - i * ew`) over literals, unlike
        // record-field splices whose bounds arrive as literals. Missing
        // this fold makes `sel_real_len` miss the element's f64 range and
        // every array-of-real element read print its raw bit pattern.
        if let Expr::Bin { op, l, r } = e {
            let (a, b) = (self.const_bound(l)?, self.const_bound(r)?);
            return match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                BinOp::Div => a.checked_div(b),
                _ => None,
            };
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
            elem_dims: HashMap::new(),
            index_enums: HashMap::new(),
            proc_dyn_locals: Vec::new(),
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
                    res_fn: None,
                    dims: Vec::new(),
                    is_vhdl: false,
                    origin: hdl_ir::ir::SignalOrigin::Normal,
                })
                .collect(),
            procs: Vec::new(),
            assigns: Vec::new(),
            functions: Vec::new(),
            scopes: Vec::new(),
            top_scope: 0,
            time_precision_fs: 1_000_000,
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
