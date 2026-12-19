//! Call-actual dimension shapes for shape-bound formals: the per-dimension
//! (low, count) expression pairs the call-side bind emits for a multi-dim
//! formal. Static dims come from the actual's recorded tables; a
//! shape-unknown actual emits runtime dim-shape reads the simulator
//! answers from the flat signal's dim table.

use super::*;

impl<'a> Lower<'a> {
    /// (lo, n) pairs as literal expressions (X-safe: a negative low folds
    /// to 0, a non-positive count to 1).
    fn lit_dims(&self, dims: &[(i64, usize)]) -> Vec<(Expr, Expr)> {
        dims.iter()
            .map(|&(lo, n)| {
                (
                    Expr::Lit(Value::from_u64(32, lo.max(0) as u64)),
                    Expr::Lit(Value::from_u64(32, n.max(1) as u64)),
                )
            })
            .collect()
    }

    /// A bare signal actual: the signal's recorded dims when known
    /// (`sig_dims`), else runtime dim-shape reads the simulator answers
    /// from the flat signal's elaboration-populated dim table. A
    /// runtime-constrained array local (fn_local_dims) binds its recorded
    /// per-dim expressions directly — a local has no elaboration dim table,
    /// so the SigAttr reads would stay X in the frame.
    fn sig_actual_dims(&self, s: SigId, formal_dims_n: usize) -> Vec<(Expr, Expr)> {
        if let Some(dims) = self.fn_local_dims.get(&s) {
            if !dims.is_empty() {
                return dims.clone();
            }
        }
        if let Some(dims) = self.sig_dims.get(&s) {
            return self.lit_dims(dims);
        }
        (0..formal_dims_n)
            .map(|k| {
                (
                    Expr::SigAttr {
                        sig: s,
                        attr: crate::ir::dim_attr(k, true),
                    },
                    Expr::SigAttr {
                        sig: s,
                        attr: crate::ir::dim_attr(k, false),
                    },
                )
            })
            .collect()
    }

    /// Per-dimension (low, count) of the actual's index shape: the shape
    /// a shape-bound formal adopts for this call (LRM 1076 §5.2).
    pub(super) fn actual_dims(
        &self,
        a: &Expr,
        node: Option<&SyntaxNode>,
        formal_dims_n: usize,
    ) -> Vec<(Expr, Expr)> {
        match a {
            Expr::Sig(s) => self.sig_actual_dims(*s, formal_dims_n),
            // A slice actual `s(msb downto lsb)` carries the slice's own
            // bounds: dim = (lsb, msb - lsb + 1).
            Expr::Sel { msb, lsb, .. } => {
                let m = self.ce(msb).and_then(|v| v.to_u64()).unwrap_or(0);
                let l = self.ce(lsb).and_then(|v| v.to_u64()).unwrap_or(0);
                vec![(
                    Expr::Lit(Value::from_u64(32, l)),
                    Expr::Lit(Value::from_u64(
                        32,
                        (m.max(l) - l.min(m))
                            .saturating_add(1)
                            .min(super::est_width::MAX_EST_WIDTH as u64),
                    )),
                )]
            }
            // A fully-indexed element select of an array-of-array root
            // (`get(arr(5), 0)`, the actual lowered as `Expr::Idx` over the
            // mem): the callee sees the ROW's own index space, whose dims
            // are the element constraint recorded at the type declaration
            // — the signal's registered dims only cover the outer index.
            Expr::Idx { e, .. } => {
                let Expr::Sig(s) = &**e else {
                    return Vec::new();
                };
                let dims = self
                    .sig_arr_type
                    .get(s)
                    .and_then(|ty| self.type_elem_dims.get(ty.as_str()).cloned())
                    .unwrap_or_default();
                self.lit_dims(&dims)
            }
            Expr::Concat(_) | Expr::Lit(_) => {
                // A folded composite constant keeps its DECLARED element
                // shape: the recorded (low, count) dims under the actual's
                // name beat the flat bit-width estimate, whose count is the
                // BIT width — wrong for multi-bit elements (an
                // `arr_t(0 to 3)` of 128-bit records is 512 bits wide, not
                // 4 elements, and the callee's `arg'range` loop then spans
                // 512 entries and reads past the value).
                if let Some(dims) = self.obj_dims.get(&self.obj_name(node)) {
                    if !dims.is_empty() {
                        return self.lit_dims(dims);
                    }
                }
                let n = self.expr_width_est(a).max(1) as u64;
                self.lit_dims(&[(0, n as usize)])
            }
            _ => {
                let dims = self
                    .obj_dims
                    .get(&self.obj_name(node))
                    .cloned()
                    .unwrap_or_default();
                self.lit_dims(&dims)
            }
        }
    }
}

impl<'a> Lower<'a> {
    /// The shape arm of the call bind: the static lo/asc from
    /// `actual_shape` plus the actual's dims, with the field-select and
    /// concat/literal rebinds; traced when a shape-unknown signal actual
    /// relies on runtime dim reads.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn bind_shaped(
        &self,
        cands: &[FuncIr],
        fname: &str,
        p: usize,
        a: &Expr,
        node: Option<&SyntaxNode>,
        lo: Expr,
        asc: Expr,
        ty: &str,
        formal_dims_n: usize,
    ) -> ShapeBind {
        let mut lo = lo;
        let mut asc = asc;
        let mut dims = self.actual_dims(a, node, formal_dims_n);
        let trace = crate::debug::TRACE_LOWER.load(std::sync::atomic::Ordering::Relaxed);
        if trace && matches!(a, Expr::Sig(s) if !self.sig_dims.contains_key(s)) {
            if formal_dims_n > 0 {
                eprintln!(
                    "[lower] call {fname} formal {p}: no static shape — {formal_dims_n} runtime dim read(s)"
                );
            } else {
                eprintln!(
                    "[lower] call {fname} formal {p}: no static shape and no formal dims — callee falls back"
                );
            }
        }
        // A record-field select actual binds the FIELD's own index
        // convention: the select's bounds are bit offsets in the packed
        // record, not index bounds (see `sel_field_shape`).
        if let Some((flo, fasc, fdims)) = self.sel_field_shape(a) {
            lo = flo;
            asc = fasc;
            dims = fdims;
        }
        // A concat/literal actual's LRM low index follows the formal's
        // recorded convention: a string formal indexes 1-based
        // ("abc" has range 1 to 3), every other array formal 0-based.
        // The generic (0, ascending) bind shifted all string-formal
        // addressing one element down (`head4`'s `arg(1 to 4)` of
        // "abcdef" read "bcde").
        if matches!(a, Expr::Concat(_) | Expr::Lit(_)) {
            self.rebind_concat_lo(cands, p, &mut lo, &mut dims);
        }
        ShapeBind {
            formal: p,
            lo,
            asc,
            dims,
            ty: ty.to_string(),
        }
    }

    /// The type-only arm (no shape to bind, but the actual carries a type
    /// mark): the dims still bind — for a shape-unknown multi-dim actual
    /// (an unconstrained or generic-constrained port) the runtime dim
    /// reads answer the callee's per-dim fold slots — without them every
    /// `'range(N)` fold on the formal collapses to one element and the
    /// get-shaped reads return garbage.
    pub(super) fn bind_type_only(
        &self,
        fname: &str,
        p: usize,
        a: &Expr,
        node: Option<&SyntaxNode>,
        ty: String,
        formal_dims_n: usize,
    ) -> ShapeBind {
        let trace = crate::debug::TRACE_LOWER.load(std::sync::atomic::Ordering::Relaxed);
        let dims = self.actual_dims(a, node, formal_dims_n);
        if trace && formal_dims_n > 0 {
            eprintln!(
                "[lower] call {fname} formal {p}: no shape bind — {formal_dims_n} runtime dim read(s) on the type-only bind"
            );
        }
        ShapeBind {
            formal: p,
            lo: Expr::Lit(Value::from_u64(32, 0)),
            asc: Expr::Lit(Value::from_u64(32, 1)),
            dims,
            ty,
        }
    }
}
