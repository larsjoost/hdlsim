//! VHDL lowering: per-dim shape derivation for constants and aggregates.
//!
//! Extracted from `attrs.rs` (pure move, no logic changes) to keep the
//! attribute-lookup module focused: `nested_agg_dims` reads a positional
//! aggregate's nesting, `dims_from_init` maps an initializer value to dims
//! (1-D by width/element count, 2-D+ by aggregate nesting), and the
//! constant-decl registration built on it.

use super::*;

impl<'a> Lower<'a> {
    /// Per-dim sizes of the first `levels` nesting levels of a positional
    /// aggregate: `((1,2,3),(4,5,6))` with `levels=2` → `[(0, 2), (0, 3)]`.
    /// Every element of an intermediate level must itself be a regular
    /// aggregate (all rows the same length); deeper nesting (e.g. vector-
    /// aggregate elements inside a 2-D row) is ignored, so the count stops
    /// at the requested depth. `None` when the shape is not a clean
    /// positional nested aggregate.
    pub(super) fn nested_agg_dims(
        &self,
        agg: &SyntaxNode,
        levels: usize,
    ) -> Option<Vec<(i64, usize)>> {
        let elems: Vec<SyntaxNode> = real_children(agg)
            .into_iter()
            .filter(|k| is_expr_node(k.kind()))
            .collect();
        if elems.is_empty() {
            return None;
        }
        let mut dims = vec![(0i64, elems.len())];
        if levels > 1 {
            let mut row_n: Option<usize> = None;
            for e in &elems {
                if e.kind() != SyntaxKind::Aggregate {
                    return None;
                }
                let n = real_children(e)
                    .into_iter()
                    .filter(|k| is_expr_node(k.kind()))
                    .count();
                if n == 0 || row_n.is_some_and(|r| r != n) {
                    return None;
                }
                row_n = Some(n);
            }
            dims.extend(self.nested_agg_dims(&elems[0], levels - 1)?);
        }
        Some(dims)
    }

    /// Dims of an unconstrained one-dimensional array object derived from its
    /// initializer: an empty string literal (`""`) has length 0; otherwise
    /// element count = packed width / element width. An empty string lowers to
    /// one NUL byte (0-width values break packing downstream), so only the
    /// syntax reveals its length. An X value has no shape — returning dims for
    /// it would fold `'length` to a wrong number instead of X.
    ///
    /// A multi-dimensional array type (`ndims > 1`) derives every dim from
    /// the positional aggregate's nesting instead — a flat width/elem count
    /// would record one dim, and every multi-index read (`c(i, j)`) would
    /// then fall back to first-index-only in `flat_const_index`.
    pub(super) fn dims_from_init(
        &mut self,
        tm: Option<&SyntaxNode>,
        init: Option<&SyntaxNode>,
        v: &Value,
    ) -> Option<Vec<(i64, usize)>> {
        if init.is_some_and(|n| self.text(n) == "\"\"") {
            return Some(vec![(0, 0)]);
        }
        let tm = tm?;
        let tn_full = self.kw(tm);
        let tn = tn_full.rsplit('.').next().unwrap_or("").to_string();
        let type_dims = match self.types.get(&tn) {
            Some(TypeInfo::Array {
                ndims, elem, dims, ..
            }) => {
                if *ndims > 1 {
                    let type_lows: Vec<i64> = dims.iter().map(|d| d.0).collect();
                    let init = init?;
                    if init.kind() != SyntaxKind::Aggregate || v.width() == 0 {
                        return None;
                    }
                    let dims = self.nested_agg_dims(init, *ndims)?;
                    let got: usize = dims.iter().map(|d| d.1).product();
                    if got.max(1) * elem.max(&1) != v.width() {
                        return None;
                    }
                    // nested_agg_dims is 0-based; the type's own range
                    // supplies the low bounds — a `2 to 9` table's row
                    // select `t(8)` addresses row `8 - 2` (see
                    // `const_dims_meta`).
                    return Some(
                        dims.into_iter()
                            .enumerate()
                            .map(|(i, (_, n))| (type_lows.get(i).copied().unwrap_or(0), n))
                            .collect(),
                    );
                }
                dims.clone()
            }
            _ => Vec::new(),
        };
        let elem = self.array_elem_width(&tn)?;
        if v.width() == 0 {
            return Some(vec![(0, 0)]);
        }
        // An X value has no shape: `'length` must fold to X, not a number.
        v.to_u64()?;
        let (n, _lo) = self.array_agg_len(v.width(), elem);
        let n = n?;
        let lo = self.init_low_bound(&tn, &type_dims, init);
        Some(vec![(lo, n)])
    }

    /// Low bound of an object's 1-D dims, derived from its type and
    /// initializer. A string-typed object initialized from a literal takes
    /// the literal's range, `1 TO n` (LRM 7.3.1 string literal index
    /// subtype) — element addressing `s(k)` is 1-based off this low bound.
    /// Otherwise the type's declared range supplies it: a `2 to 9` table's
    /// row select `t(8)` addresses row `8 - 2` (see `const_dims_meta`).
    /// Finally, a named-choice aggregate's bounds are its choices (LRM
    /// 9.3.3.1): `(2 => a, 8 => b, others => c)` places element 2 first.
    /// Positional/nesting-derived shapes keep 0.
    fn init_low_bound(
        &mut self,
        tn: &str,
        type_dims: &[(i64, usize)],
        init: Option<&SyntaxNode>,
    ) -> i64 {
        let stringish = tn == "string"
            || matches!(
                self.types.get(tn),
                Some(TypeInfo::Array {
                    elem_name: Some(en),
                    ..
                }) if en == "character" || en == "char"
            )
            || self.type_elem.get(tn) == Some(&8);
        if stringish {
            return 1;
        }
        if let Some(first) = type_dims.first() {
            return first.0;
        }
        init.and_then(|i| self.named_choice_low(i)).unwrap_or(0)
    }

    /// Low bound of a named-only array-aggregate initializer: the smallest
    /// index choice (LRM 9.3.3.1 — the aggregate's bounds come from its
    /// choices). `None` for positional or unscannable inits. The scan is
    /// speculative: choice expressions that fail to fold (a record
    /// aggregate's field name) must not leak diagnostics.
    fn named_choice_low(&mut self, init: &SyntaxNode) -> Option<i64> {
        if init.kind() != SyntaxKind::Aggregate {
            return None;
        }
        let kids = real_children(init);
        self.suppress_err += 1;
        let scan = self.array_agg_scan(&kids, &HashMap::new());
        self.suppress_err -= 1;
        let scan = scan?;
        if scan.named.is_empty() || !scan.positional.is_empty() {
            return None;
        }
        scan.named.iter().map(|(iv, _)| *iv).min()
    }

    /// Register `obj_dims` for a constant from its initializer (see
    /// `dims_from_init`), under the same `--trace-lower` trail as
    /// `set_sig_dims_from_constraint`. Existing entries win: an inline
    /// constraint at the declaration is more specific than the value's shape.
    pub(super) fn set_obj_dims_from_init(
        &mut self,
        name: &str,
        tm: Option<&SyntaxNode>,
        init: Option<&SyntaxNode>,
        v: &Value,
    ) {
        if self.obj_dims.contains_key(name) {
            return;
        }
        if let Some(dims) = self.dims_from_init(tm, init, v) {
            if crate::debug::TRACE_LOWER.load(std::sync::atomic::Ordering::Relaxed) {
                eprintln!("[lower] obj_dims[{name}] = {dims:?} via initializer");
            }
            // Value-shape dims address MSB-first direct (element k = value
            // element k): the ascending mapping, so a recorded decl
            // constraint's direction wins and stays untouched.
            self.obj_asc
                .entry(name.to_string())
                .or_insert(vec![true; dims.len()]);
            self.obj_dims.insert(name.to_string(), dims);
        }
    }

    /// Element count and flat low bound for an array aggregate derived from
    /// a width that already includes the constraint (record field width):
    /// `n = width / element_width`. Decl-site ranges lose their low bound at
    /// this level — flat positions assume it is the low index;
    /// `others`-only and positional aggregates are unaffected.
    pub(super) fn array_agg_len(&self, fw: usize, elem: usize) -> (Option<usize>, i64) {
        let elem = elem.max(1);
        if fw >= elem && fw % elem == 0 {
            (Some(fw / elem), 0)
        } else {
            (None, 0)
        }
    }
}
