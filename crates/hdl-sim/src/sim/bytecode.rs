//! Compiled expression bytecode: `Expr` trees of stable ownership (flat
//! assigns, function bodies, the statement arena — everything except the
//! per-call clones that `stable_trees` disarms) are compiled once into a
//! flat op stream (`bytecode/compile.rs`) and evaluated by a stack loop
//! (`bytecode/run.rs`) instead of recursive pointer-chasing through the
//! `Box<Expr>` tree. The compile key includes the frame length, so the
//! operands' (real, signed) type flags are baked into each op — the runtime
//! does zero flag walks.
//!
//! Trees containing a `Call` are not compiled (the call machinery takes
//! `&[Expr]` arguments and shape binds); they take the tree walk, exactly
//! as before. Child module of `sim` so it can read the kernel's private
//! fields, the same pattern as `sim/ckpt.rs`.

mod compile;
mod run;

use super::type_flags::PtrHasher;
use super::Simulator;
use hdl_ir::value::Value;
use hdl_ir::{BinOp, Expr, UnOp};
use std::collections::HashMap;
use std::rc::Rc;

/// One compiled operation. The program is a flat `Vec<Op>` — evaluation is
/// one dispatch loop over contiguous memory.
pub(super) enum Op {
    /// Push `consts[i]` (a cloned literal).
    Const(u32),
    /// Push the f64 bits as a real value.
    RealConst(f64),
    /// Push signal/frame-slot `sig` (locals resolve at runtime).
    Sig(u32),
    /// Push `sig'attr` (`strs[i]` is the attribute name).
    SigAttr(u32, u32),
    /// Pop r, l, push l op r. The u8 packs the operands' baked flags:
    /// bit0 l.real, bit1 l.signed, bit2 r.real, bit3 r.signed.
    Bin(BinOp, u8),
    /// Pop v, push unary op v (bool = operand's baked real flag).
    Un(UnOp, bool),
    /// Pop condition; if not truthy, jump to the absolute op index.
    Jz(usize),
    /// Jump to the absolute op index.
    Jmp(usize),
    /// Pop `n` parts (pushed in order, parts[0] first = MSB), push concat.
    Concat(u32),
    /// Pop value, pop count, push the value replicated count times.
    Replicate,
    /// Pop v, push v resized to `width` (sign-extend when `signed`).
    Resize(usize, bool),
    /// Pop lsb, msb, v, push v.slice(msb, lsb).
    Sel,
    /// [`Op::Sel`] on a real-typed record field: the slice keeps the
    /// IEEE-754 marker (compile-time `sel_real_len` decided).
    SelReal,
    /// Pop address, push the memory word `sig[addr]`.
    IdxMem(u32),
    /// Pop v, pop address, push v.bit(addr) (address unknown → X).
    IdxBit,
    /// Pop v, push the edge test: `rising` on `sig` (`u32::MAX` = the
    /// operand was not a plain signal → X).
    Edge(bool, u32),
    /// Pop v, push `sig`'s previous-delta value (`u32::MAX` → v unchanged).
    Prev(u32),
    /// Pop v, push to_integer(v). u8 = baked flags: bit0 real, bit1 signed.
    ToInt(u8),
    /// Pop v, push its image string. (bool = boolean spelling, u8 = flags,
    /// u32 = index into the code's enum-literal tables or `u32::MAX`).
    ToString(bool, u8, u32),
    /// Pop v, push the streamed value in `slice`-wide chunks.
    Stream(u32),
}

/// One compiled expression: the op stream plus its constant/attribute
/// pools.
pub(crate) struct ExprCode {
    ops: Vec<Op>,
    consts: Vec<Value>,
    strs: Vec<String>,
    /// Enum literal tables for `ToString` image ops (indexed by the op's
    /// third field; `u32::MAX` = no table).
    lits: Vec<Vec<String>>,
}

/// Compile-cache cap: entries are (tree, frame-length) keyed and the trees
/// are Simulator-lifetime-stable, so capped entries never go stale — at the
/// cap the cache stops inserting (clearing would only thrash re-compiles).
const CODE_CAP: usize = 1 << 18;

/// Trees smaller than this tree-walk: the probe + dispatch overhead is not
/// paid back on a handful of nodes (measured: a 3-op RHS runs slower as
/// bytecode, an 80-op chain 2.8x faster).
const MIN_OPS: usize = 8;

impl Simulator {
    /// The compiled form of `e` for a frame of `tag` slots (0 = no frame),
    /// compiling and caching on first use. `None` when the tree is
    /// uncompilable (a `Call`) or below [`MIN_OPS`] — the caller tree-walks
    /// it. Negatives are cached too, so the compile is not retried per eval.
    pub(super) fn expr_code_for(&self, e: &Expr, tag: u32) -> Option<Rc<ExprCode>> {
        let key = (e as *const Expr, tag);
        if let Some(c) = self.expr_code.borrow().get(&key) {
            return c.clone();
        }
        let len = if tag == 0 {
            None
        } else {
            Some(tag as usize - 1)
        };
        let code = self.compile_expr(e, len).filter(|c| c.ops.len() >= MIN_OPS);
        {
            let mut map = self.expr_code.borrow_mut();
            if map.len() < CODE_CAP {
                map.insert(key, code.clone());
            }
        }
        code
    }

    /// Compile `e` into a fresh `ExprCode`, or `None` if the tree contains a
    /// `Call` (which the op set does not cover — it tree-walks instead).
    fn compile_expr(&self, e: &Expr, locals_len: Option<usize>) -> Option<Rc<ExprCode>> {
        let mut p = compile::Pools::default();
        if !self.emit_expr(e, locals_len, &mut p) {
            return None;
        }
        Some(Rc::new(p.into_code()))
    }
}

/// Type alias for the compile cache (see [`Simulator::expr_code`]).
pub(super) type CodeMemo =
    HashMap<(*const Expr, u32), Option<Rc<ExprCode>>, std::hash::BuildHasherDefault<PtrHasher>>;

#[cfg(test)]
mod tests {
    use super::*;
    use hdl_ir::elab::{Flat, FlatSig, Scope};
    use hdl_ir::ir::SigKind;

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
            scopes: vec![Scope {
                name: String::new(),
                parent: None,
            }],
            top_scope: 0,
            time_precision_fs: 1_000_000,
        };
        Simulator::new(flat)
    }

    /// Every tree must evaluate identically through the bytecode
    /// dispatcher and the plain tree walk (the cached run included).
    fn check_agrees(sim: &Simulator, trees: &[Expr]) {
        for t in trees {
            let via_tree = sim.eval_tree(t, None);
            let via_code = sim.eval_expr(t, None); // dispatcher → bytecode
            assert_eq!(via_tree, via_code, "mismatch on {t:?}");
            // And the cached run must agree a second time.
            assert_eq!(sim.eval_expr(t, None), via_tree);
        }
    }

    /// Arithmetic and the ternary, through both evaluators.
    #[test]
    fn bytecode_matches_tree_walk_arith_cond() {
        let mut sim = sim_with(&[(8, false), (8, true), (1, false), (32, false)]);
        sim.vals[0] = Value::from_u64(8, 200);
        sim.vals[1] = Value::from_u64(8, 100);
        sim.vals[2] = Value::from_u64(1, 1);
        sim.vals[3] = Value::from_u64(32, 7);
        let bin = |op: BinOp, l: Expr, r: Expr| Expr::Bin {
            op,
            l: Box::new(l),
            r: Box::new(r),
        };
        let sig = |i: u32| Expr::Sig(i);
        check_agrees(
            &sim,
            &[
                bin(BinOp::Add, sig(0), sig(1)),
                bin(BinOp::Mul, sig(0), Expr::Lit(Value::from_u64(8, 3))),
                bin(BinOp::Lt, sig(0), sig(1)),
                Expr::Cond {
                    c: Box::new(bin(BinOp::Ge, sig(0), sig(1))),
                    t: Box::new(sig(0)),
                    e: Box::new(Expr::Un {
                        op: UnOp::BNot,
                        e: Box::new(sig(1)),
                    }),
                },
            ],
        );
    }

    /// The compound/index/edge/convert shapes, through both evaluators.
    #[test]
    fn bytecode_matches_tree_walk_shapes() {
        let mut sim = sim_with(&[(8, false), (8, true), (1, false), (32, false)]);
        sim.vals[0] = Value::from_u64(8, 200);
        sim.vals[1] = Value::from_u64(8, 100);
        sim.vals[2] = Value::from_u64(1, 1);
        sim.vals[3] = Value::from_u64(32, 7);
        let sig = |i: u32| Expr::Sig(i);
        check_agrees(
            &sim,
            &[
                Expr::Concat(vec![sig(2), sig(0)]),
                Expr::Replicate {
                    count: Box::new(Expr::Lit(Value::from_u64(32, 3))),
                    e: Box::new(sig(2)),
                },
                Expr::Resize {
                    e: Box::new(sig(0)),
                    width: 16,
                    signed: false,
                },
                Expr::Sel {
                    e: Box::new(sig(0)),
                    msb: Box::new(Expr::Lit(Value::from_u64(32, 5))),
                    lsb: Box::new(Expr::Lit(Value::from_u64(32, 2))),
                },
                Expr::Idx {
                    e: Box::new(sig(0)),
                    i: Box::new(Expr::Lit(Value::from_u64(32, 3))),
                },
                Expr::Rising(Box::new(sig(2))),
                Expr::Prev(Box::new(sig(0))),
                Expr::ToInt(Box::new(sig(3))),
                Expr::Stream {
                    e: Box::new(sig(0)),
                    slice: 4,
                },
                Expr::SigAttr {
                    sig: 0,
                    attr: "length",
                },
            ],
        );
    }

    /// A Call makes the tree uncompilable: the dispatcher must fall back to
    /// the tree walk (and still produce the same value).
    #[test]
    fn call_trees_fall_back_to_tree_walk() {
        let mut sim = sim_with(&[(32, false)]);
        sim.vals[0] = Value::from_u64(32, 42);
        let t = Expr::Call {
            name: "clog2".to_string(),
            args: vec![Expr::Sig(0)],
            shapes: Vec::new(),
        };
        assert_eq!(sim.eval_expr(&t, None), sim.eval_tree(&t, None));
        // The call tree is cached as a negative (None) so the compile is
        // not retried on every evaluation.
        assert!(matches!(
            sim.expr_code.borrow().get(&(&t as *const Expr, 0)),
            Some(None)
        ));
    }
}
