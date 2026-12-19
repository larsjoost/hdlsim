//! Multi-dimensional mem-chain linearization: index groups over a
//! mem-backed signal with more than one registered dim group
//! (`m : mat_t(0 TO 2)(0 TO 1)`), plus the innermost-element type walk
//! that names the addressed word's type. Split out of `chains.rs` to keep
//! every module at its standards baseline.

use super::*;
use crate::vhdl_lower::width::remapped_sel_bounds;

impl<'a> Lower<'a> {
    /// Flatten a multi-dimensional index group against the signal's
    /// registered dims; an arity mismatch fails the chain.
    pub(super) fn multi_dim_idx(
        &mut self,
        sid: SigId,
        args: &[SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let sd = self.sig_dims.get(&sid).cloned()?;
        if sd.len() != args.len() {
            return None;
        }
        let ord = flatten_dims(args, &sd, env, self);
        // A flat slot's image is canonical (element 'left at the MSB end),
        // so the flat element position wraps in a direction-independent
        // window — the same wrap `flat_index_call` and `slot_type_fold`
        // produce. A raw `Idx` would address bit `ord` of the flat value,
        // mirrored against every whole-image reader (row windows, whole
        // copies), so element writes land row-reversed. Mem-backed arrays
        // keep the raw fold: `Idx` on a memory reads whole words by
        // element ordinal, and each word's bits are already MSB-first.
        if self.mems.contains_key(&sid) {
            return Some(Expr::Idx {
                e: Box::new(Expr::Sig(sid)),
                i: Box::new(ord),
            });
        }
        let ew = self.sig_elem.get(&sid).copied().unwrap_or(1).max(1) as u64;
        let (msb, lsb) =
            remapped_sel_bounds(self.slot_width_expr(sid), ew, 0, true, ord.clone(), ord);
        Some(Expr::Sel {
            e: Box::new(Expr::Sig(sid)),
            msb: Box::new(msb),
            lsb: Box::new(lsb),
        })
    }

    /// Multi-dim mem chain state for a chain root: only a mem-backed signal
    /// whose registered dims carry more than one index group.
    pub(super) fn mem_chain_root(&self, cur: &Expr) -> Option<MemChain> {
        let Expr::Sig(sid) = cur else {
            return None;
        };
        if !self.mems.contains_key(sid) {
            return None;
        }
        let dims = self.sig_dims.get(sid)?;
        if dims.len() <= 1 {
            return None;
        }
        Some(MemChain {
            sid: *sid,
            dims: dims.clone(),
            applied: 0,
            flat: None,
        })
    }

    /// Apply one index group to the next unconsumed dims of a multi-dim
    /// mem chain, linearizing left to right: `(i-lo0)*n1 + (j-lo1)`, the
    /// same formula as `flatten_dims`. `None` when the group addresses more
    /// dims than remain (the caller falls back to the legacy shapes).
    pub(super) fn md_apply_index(
        &mut self,
        mc: &mut MemChain,
        args: &[SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> Option<()> {
        if args.len() > mc.dims.len() - mc.applied {
            return None;
        }
        for (arg, &(lo, n)) in args.iter().zip(mc.dims[mc.applied..].iter()) {
            let a = Expr::Bin {
                op: BinOp::Sub,
                l: Box::new(self.lower_expr(arg, env)),
                r: Box::new(Expr::Lit(Value::from_u64(32, lo as u64))),
            };
            mc.flat = Some(match mc.flat.take() {
                None => a,
                Some(f) => Expr::Bin {
                    op: BinOp::Add,
                    l: Box::new(Expr::Bin {
                        op: BinOp::Mul,
                        l: Box::new(f),
                        r: Box::new(Expr::Lit(Value::from_u64(32, n as u64))),
                    }),
                    r: Box::new(a),
                },
            });
            mc.applied += 1;
        }
        Some(())
    }

    /// The remaining subarray of a partially indexed multi-dim mem chain:
    /// a Concat of one memory word per still-unconsumed element, so the
    /// value flows through the established whole-array paths (variable
    /// copies, record/array reads, aggregate assignment targets). The
    /// partial index over the consumed dims scales by the remaining dims'
    /// product (`m(2)` of a 3×2 array starts at word 4, not word 2).
    pub(super) fn md_subarray_value(&self, mc: &MemChain) -> Option<Expr> {
        let flat = mc.flat.clone()?;
        let rem: usize = mc.dims[mc.applied..].iter().map(|d| d.1).product();
        let parts = (0..rem as u64)
            .map(|j| Expr::Idx {
                e: Box::new(Expr::Sig(mc.sid)),
                i: Box::new(Expr::Bin {
                    op: BinOp::Add,
                    l: Box::new(Expr::Bin {
                        op: BinOp::Mul,
                        l: Box::new(flat.clone()),
                        r: Box::new(Expr::Lit(Value::from_u64(32, rem as u64))),
                    }),
                    r: Box::new(Expr::Lit(Value::from_u64(32, j))),
                }),
            })
            .collect();
        Some(Expr::Concat(parts))
    }

    /// The innermost element type of an array type chain: follow elem_name
    /// through array types (`mat_t` → `arr_t` → `rec_t`). The cap bounds a
    /// cyclic registration, which would otherwise loop forever.
    pub(super) fn innermost_elem_ty(&self, tn: &str) -> Option<String> {
        let mut cur = tn.to_ascii_lowercase();
        for _ in 0..16 {
            match self.types.get(&cur) {
                Some(TypeInfo::Array {
                    elem_name: Some(en),
                    ..
                }) => cur = en.to_ascii_lowercase(),
                _ => return Some(cur),
            }
        }
        None
    }
}
