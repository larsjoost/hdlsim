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
        &self,
        tm: Option<&SyntaxNode>,
        init: Option<&SyntaxNode>,
        v: &Value,
    ) -> Option<Vec<(i64, usize)>> {
        if init.is_some_and(|n| self.text(n) == "\"\"") {
            return Some(vec![(0, 0)]);
        }
        let tm = tm?;
        let tn_full = self.kw(tm);
        let tn = tn_full.rsplit('.').next().unwrap_or("");
        if let Some(TypeInfo::Array { ndims, elem, .. }) = self.types.get(tn) {
            if *ndims > 1 {
                let init = init?;
                if init.kind() != SyntaxKind::Aggregate || v.width() == 0 {
                    return None;
                }
                let dims = self.nested_agg_dims(init, *ndims)?;
                let got: usize = dims.iter().map(|d| d.1).product();
                if got.max(1) * elem.max(&1) != v.width() {
                    return None;
                }
                return Some(dims);
            }
        }
        let elem = self.array_elem_width(tn)?;
        if v.width() == 0 {
            return Some(vec![(0, 0)]);
        }
        // An X value has no shape: `'length` must fold to X, not a number.
        v.to_u64()?;
        let (n, _lo) = self.array_agg_len(v.width(), elem);
        let n = n?;
        // A string-typed object initialized from a literal takes the
        // literal's range, `1 TO n` (LRM 7.3.1 string literal index
        // subtype) — element addressing `s(k)` is 1-based off this low
        // bound. Other array types keep the element-count shape with a
        // 0-based flat mapping: an 8-bit-element vector array
        // (`array (natural range <>) of std_ulogic_vector(0 to 7)`) is
        // not a string, and its declared range reads 0-based here.
        let stringish = tn == "string"
            || matches!(
                self.types.get(tn),
                Some(TypeInfo::Array {
                    elem_name: Some(en),
                    ..
                }) if en == "character" || en == "char"
            )
            || self.type_elem.get(tn) == Some(&8);
        let lo = if stringish { 1 } else { 0 };
        Some(vec![(lo, n)])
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
