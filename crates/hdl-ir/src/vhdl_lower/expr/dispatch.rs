//! The fname dispatch tail of VHDL call lowering: after the sequential
//! early-return routes in `super::call`, the call name selects between
//! signal indexing, shift/rotate and vendor-shift folds, edge and type
//! conversions, resizes, operator-symbol calls, subprogram aliases, and
//! the plain runtime call. Family helpers mirror the original match-arm
//! order; each returns `None` when its name/arity guard does not hold,
//! reproducing the match's fall-through.

use super::dispatch_shift::lit_dim_pairs;
use super::*;
use crate::vhdl_lower::width::remapped_sel_bounds;
use hdl_syntax::expect_invariant;

impl<'a> Lower<'a> {
    /// The fname dispatch, in the original match-arm order: the signal-
    /// index guard first (it is a catch-all guard, so it must win over
    /// the fname-specific arms), then the shift/conversion/operator/
    /// alias families, and finally the plain call. Each family helper
    /// returns `None` when its name/arity guard does not hold, which
    /// reproduces the match's fall-through to the next arm.
    // The call's span rides along for the unresolved-callee diagnostic
    // (LRM 10.3 analysis error) — the lowered pieces it dispatches on
    // carry no span of their own (same shape as `bind_shaped`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dispatch_call(
        &mut self,
        base_id: Option<SigId>,
        fname: String,
        args: Vec<Expr>,
        arg_nodes: &[SyntaxNode],
        named: &NamedArgs,
        env: &HashMap<String, Value>,
        span: Span,
        callee_indexed: bool,
    ) -> Expr {
        // Indexed write/read of a signal: v(i) → Idx; multi-dimensional
        // v(i, j, …) → flat index ((i-lo0)*n1 + (j-lo1))*… via sig_dims.
        // A name that is also a declared function stays a call in call
        // position: inside the function's own body the name resolves to
        // the result slot (slot 0), which must not turn a recursive call
        // into an index of that slot. A FORMAL hides a use-clause-visible
        // homograph function (LRM 10.3): `arg(i)` inside a subprogram
        // whose formal is `arg` is the formal's indexed read even when an
        // `ARG` function is in scope (ieee.math_complex), so formals take
        // the index route regardless. Slot 0 is never in `fn_formals`.
        if let Some(base) = base_id {
            if !args.is_empty() && (!self.has_visible_fn(&fname) || self.fn_formals.contains(&base))
            {
                return self.signal_index_call(base, &fname, &args);
            }
        }
        if let Some(ex) = self.shift_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.vendor_shift_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.edge_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.int_convert_call(&fname, &args, arg_nodes) {
            return ex;
        }
        if let Some(ex) = self.real_convert_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.resize_call(&fname, &args, env) {
            return ex;
        }
        if let Some(ex) = self.resize_signed_call(&fname, &args, env) {
            return ex;
        }
        if let Some(ex) = self.type_convert_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.operator_call(&fname, &args, arg_nodes) {
            return ex;
        }
        if let Some(ex) = self.unary_op_call(&fname, &args, arg_nodes) {
            return ex;
        }
        if let Some(ex) = self.alias_call(&fname, &args, arg_nodes) {
            return ex;
        }
        if let Some(ex) = self.math_real_call(&fname, &args) {
            return ex;
        }
        self.plain_call(span, fname, args, arg_nodes, named, callee_indexed)
    }

    /// Bodiless `ieee.math_real` transcendentals (`sqrt`, `log`, `arctan`,
    /// …): the embedded spec declares them without bodies — the comment at
    /// the spec says their calls lower to the simulator's real-math
    /// builtins, which is this route. A design function with a body
    /// (direct or through a merged package) shadows the builtin and keeps
    /// the plain call; so does any other arity.
    fn math_real_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        if self.design_fn_has_body(fname) {
            return None;
        }
        let arity = match fname {
            "arctan" => 1..=2,
            "sqrt" | "log" | "log2" | "log10" | "exp" | "sin" | "cos" | "tan" | "arcsin"
            | "arccos" | "arctanh" | "floor" | "ceil" | "round" | "trunc" => 1..=1,
            _ => return None,
        };
        if !arity.contains(&args.len()) {
            return None;
        }
        Some(Expr::Call {
            name: format!("$mathreal::{fname}"),
            args: args.to_vec(),
            shapes: Vec::new(),
        })
    }

    /// Whether a design subprogram with a body (not a bodiless forward
    /// stub) is visible under `fname`, in this file's scoped direct map
    /// or any merged package. Package-only functions register in
    /// `funcs_ce` (see the field docs in `env.rs`).
    fn design_fn_has_body(&self, fname: &str) -> bool {
        let has_body = |cands: &Vec<FuncIr>| cands.iter().any(|f| !crate::ir::is_bodiless(&f.body));
        self.func_cands(fname).is_some_and(|(_, c)| has_body(c))
            || self
                .funcs_ce
                .get(&fname.to_ascii_lowercase())
                .is_some_and(|c| c.iter().any(|f| !crate::ir::is_bodiless(&f.body)))
    }

    /// Signal indexing under the dispatch's first guard: multi-
    /// dimensional flat indexing via `sig_dims`, then single-index
    /// element select, then the plain call fallback.
    fn signal_index_call(&mut self, base: SigId, fname: &str, args: &[Expr]) -> Expr {
        // 1-D arrays of multi-bit elements must scale the element select
        // (`elem_sel`): the flat fold's raw `Idx` reads one bit at flat
        // position k, which for a 32-bit-element array is one bit of
        // element 0, not element k. Mem-backed arrays keep the fold (the
        // kernel's `Idx` on a memory reads whole words); multi-dimensional
        // bases keep it too.
        if args.len() == 1 && !self.mems.contains_key(&base) {
            let k = &args[0];
            if let Some(se) = self.elem_sel(base, k) {
                return se;
            }
            return Expr::Idx {
                e: Box::new(Expr::Sig(base)),
                i: Box::new(k.clone()),
            };
        }
        // A partial index (`sig(i)` on a 2-D signal — a row select) folds
        // the leading indices to a flat start ordinal and selects the
        // trailing dims' product as one element. Without this the select
        // falls to the unresolved-call fallback, whose write path the
        // kernel cannot target (the write is silently dropped).
        if let Some(ex) = self.partial_index_sel(base, args) {
            return ex;
        }
        if let Some(ex) = self.flat_index_call(base, args) {
            return ex;
        }
        Expr::Call {
            name: fname.to_string(),
            args: args.to_vec(),
            shapes: Vec::new(),
        }
    }

    /// Multi-dimensional index fold: ((i-lo0)*n1 + (j-lo1))*… over the
    /// recorded per-dimension (low, size) pairs. A shape-bound subprogram
    /// formal has no recorded dims — its shape arrives with the call — so
    /// the fold reads the callee's hidden per-dimension (lo, size) slots
    /// bound by `fill_hidden` at runtime.
    fn flat_index_call(&self, base: SigId, args: &[Expr]) -> Option<Expr> {
        if args.is_empty() {
            return None;
        }
        if let Some(bd) = self.formal_dims.get(&base) {
            if bd.len() == args.len() {
                let pairs: Vec<(BinOp, Expr, Expr)> = bd
                    .iter()
                    .map(|&(lo, n)| (BinOp::Sub, Expr::Sig(lo), Expr::Sig(n)))
                    .collect();
                // The fold yields a flat element POSITION; a formal's frame
                // image is canonical (element 'left at the MSB end), so the
                // position wraps in a direction-independent window — the
                // same wrap a 1-D formal's `elem_sel` produces.
                let flat = self.fold_flat_args(args, &pairs);
                let ew = self.sig_elem.get(&base).copied().unwrap_or(1).max(1) as u64;
                let (msb, lsb) = remapped_sel_bounds(
                    self.slot_width_expr(base),
                    ew,
                    0,
                    true,
                    flat.clone(),
                    flat,
                );
                return Some(Expr::Sel {
                    e: Box::new(Expr::Sig(base)),
                    msb: Box::new(msb),
                    lsb: Box::new(lsb),
                });
            }
        }
        if let Some(dims) = self.sig_dims.get(&base) {
            if dims.len() != args.len() {
                return None;
            }
            let pairs = lit_dim_pairs(dims);
            let flat = self.fold_flat_args(args, &pairs);
            // Mem-backed signal: the flat fold is a raw word index (each
            // word's bits are already MSB-first). A flat slot's image is
            // canonical, so the flat element position wraps in the same
            // direction-independent window the formal arm above produces.
            if self.mems.contains_key(&base) {
                return Some(Expr::Idx {
                    e: Box::new(Expr::Sig(base)),
                    i: Box::new(flat),
                });
            }
            let ew = self.sig_elem.get(&base).copied().unwrap_or(1).max(1) as u64;
            let (msb, lsb) =
                remapped_sel_bounds(self.slot_width_expr(base), ew, 0, true, flat.clone(), flat);
            return Some(Expr::Sel {
                e: Box::new(Expr::Sig(base)),
                msb: Box::new(msb),
                lsb: Box::new(lsb),
            });
        }
        self.fn_local_dims_fold(base, args)
            .or_else(|| self.slot_type_fold(base, args))
    }

    /// A partial index — fewer indices than the base has dimensions
    /// (`sig(i)` on a 2-D signal, a row select) — selects the trailing
    /// dimensions' product as one element starting at the leading fold.
    /// A flat slot wraps the span in the canonical mirrored window; a
    /// mem-backed base (one word per innermost element) is a word index
    /// when the span is one element, else a word range over the flat
    /// mirror image. Returns `None` when the base's dims don't cover the
    /// case (unknown dims): the caller's fallback keeps the call form.
    fn partial_index_sel(&self, base: SigId, args: &[Expr]) -> Option<Expr> {
        if args.is_empty() {
            return None;
        }
        let dims: Vec<(i64, usize)> = match self.sig_dims.get(&base) {
            Some(d) => d.clone(),
            None => {
                let tn = self.sig_type.get(&base)?;
                match self.types.get(tn) {
                    Some(TypeInfo::Array { dims, .. }) if !dims.is_empty() => dims.clone(),
                    _ => return None,
                }
            }
        };
        if dims.len() <= args.len() {
            return None;
        }
        let pairs = lit_dim_pairs(&dims[..args.len()]);
        let flat = self.fold_flat_args(args, &pairs);
        let trail: u64 = dims[args.len()..]
            .iter()
            .map(|&(_, n)| n as u64)
            .product::<u64>()
            .max(1);
        let ew = self.sig_elem.get(&base).copied().unwrap_or(1).max(1) as u64;
        // The row is one element of `trail * ew` bits at position `flat`
        // (row units): a flat slot's width expr carries the span; a
        // mem-backed base's mirror image is word-wide, so the window runs
        // over the whole mirror (the kernel's slice write redistributes
        // the covered words).
        let ew_span = trail * ew;
        let w_expr = if self.mems.contains_key(&base) {
            let total: u64 = dims.iter().map(|&(_, n)| n as u64).product::<u64>().max(1) * ew;
            Expr::Lit(Value::from_u64(32, total))
        } else {
            self.slot_width_expr(base)
        };
        let (msb, lsb) = remapped_sel_bounds(w_expr, ew_span, 0, true, flat.clone(), flat);
        Some(Expr::Sel {
            e: Box::new(Expr::Sig(base)),
            msb: Box::new(msb),
            lsb: Box::new(lsb),
        })
    }

    /// Multi-dim fold for a subprogram formal/local slot: those carry no
    /// `sig_dims` entry inside the body (slot shapes are dropped on subprogram
    /// entry), so a constrained array-typed slot folds against its declared
    /// type's dims. The fold yields a flat element POSITION, which wraps in
    /// the canonical mirrored window (element 'left at the MSB end) — the
    /// same shape the shape-bound formal arm of `flat_index_call` produces.
    fn slot_type_fold(&self, base: SigId, args: &[Expr]) -> Option<Expr> {
        let dims = self
            .sig_type
            .get(&base)
            .and_then(|tn| match self.types.get(tn) {
                Some(TypeInfo::Array { dims, .. }) if !dims.is_empty() => Some(dims.clone()),
                _ => None,
            })?;
        if dims.len() != args.len() {
            return None;
        }
        let pairs = lit_dim_pairs(&dims);
        let flat = self.fold_flat_args(args, &pairs);
        let ew = self.sig_elem.get(&base).copied().unwrap_or(1).max(1) as u64;
        let (msb, lsb) =
            remapped_sel_bounds(self.slot_width_expr(base), ew, 0, true, flat.clone(), flat);
        Some(Expr::Sel {
            e: Box::new(Expr::Sig(base)),
            msb: Box::new(msb),
            lsb: Box::new(lsb),
        })
    }

    /// Multi-dim fold for a local slot whose array constraint is
    /// runtime-valued (`variable m : matrix_t(0 to cx-1, 0 to cy-1)`): the
    /// declared type's dims are empty (unconstrained mark), so the fold
    /// reads the per-dimension (lo, size) expressions recorded at
    /// registration (`fn_local_dims`). Same flat-position-then-mirror shape
    /// as `slot_type_fold`.
    fn fn_local_dims_fold(&self, base: SigId, args: &[Expr]) -> Option<Expr> {
        let pairs = self.fn_local_dims.get(&base)?;
        if pairs.len() != args.len() {
            return None;
        }
        let pairs: Vec<(BinOp, Expr, Expr)> = pairs
            .iter()
            .map(|(lo, n)| (BinOp::Sub, lo.clone(), n.clone()))
            .collect();
        let flat = self.fold_flat_args(args, &pairs);
        let ew = self.sig_elem.get(&base).copied().unwrap_or(1).max(1) as u64;
        let (msb, lsb) =
            remapped_sel_bounds(self.slot_width_expr(base), ew, 0, true, flat.clone(), flat);
        Some(Expr::Sel {
            e: Box::new(Expr::Sig(base)),
            msb: Box::new(msb),
            lsb: Box::new(lsb),
        })
    }

    /// The fold body shared by the static (literal) and shape-bound
    /// (hidden-slot) dimension sources: each step multiplies the
    /// accumulated flat index by this dimension's size and adds the
    /// rebased argument, yielding the flat element position. Rebase ops
    /// ride with the bounds: a negative dimension base is an ADD of its
    /// magnitude (the kernel's values are unsigned).
    pub(super) fn fold_flat_args(&self, args: &[Expr], pairs: &[(BinOp, Expr, Expr)]) -> Expr {
        let mut flat: Option<Expr> = None;
        for (arg, (op, bound, n)) in args.iter().zip(pairs.iter()) {
            let a = Expr::Bin {
                op: *op,
                l: Box::new(arg.clone()),
                r: Box::new(bound.clone()),
            };
            flat = Some(match flat {
                None => a,
                Some(f) => Expr::Bin {
                    op: BinOp::Add,
                    l: Box::new(Expr::Bin {
                        op: BinOp::Mul,
                        l: Box::new(f),
                        r: Box::new(n.clone()),
                    }),
                    r: Box::new(a),
                },
            });
        }
        expect_invariant!(
            flat,
            "dims.len() == args.len() and args is non-empty, so the fold assigned flat"
        )
    }
}
