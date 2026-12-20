//! Multi-dimensional positional array aggregates: shape derivation from the
//! aggregate's own nesting and row-major lowering of 2-D+ table constants.

use super::super::*;
use super::AggRange;

impl<'a> Lower<'a> {
    /// Shape (per-dimension (low, size), nesting order) of a positional
    /// aggregate initializer against an UNCONSTRAINED array type, from
    /// the aggregate's own nesting. The type-derived `array_agg_len` n is
    /// wrong here (an enum array's resolved width is its element width,
    /// a 2-D type's is its cell width) — the slots path then rejects the
    /// aggregate and the generic fallback packs char literals as
    /// metabits/ASCII. Only a clean positional aggregate takes this
    /// shape; named/others keep the legacy `array_agg_len` path. `None`
    /// falls back to it.
    pub(crate) fn positional_agg_dims(
        &mut self,
        e: &SyntaxNode,
        tn: &str,
    ) -> Option<Vec<(i64, usize)>> {
        let Some(TypeInfo::Array { ndims, .. }) = self.types.get(tn).cloned() else {
            return None;
        };
        let scan = self.array_agg_scan(&real_children(e), &HashMap::new())?;
        if !scan.named.is_empty()
            || !scan.dyn_named.is_empty()
            || scan.others.is_some()
            || scan.positional.is_empty()
        {
            return None;
        }
        self.nested_agg_dims(e, ndims)
    }

    /// Positional multi-dimensional aggregate (2-D+ table constant):
    /// lower each outer row recursively as a 1-D aggregate and concat
    /// rows (row-major, first row at the MSB end — the `i0 * n1 + i1`
    /// index math); the generic slot path would Resize-truncate each row
    /// to the CELL width. `dims` = per-dimension (low, size) in nesting
    /// order. `None` keeps the generic path.
    pub(crate) fn const_agg_flat_rows(
        &mut self,
        e: &SyntaxNode,
        tn: &str,
        dims: &[(i64, usize)],
        dir_down: bool,
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let Some(TypeInfo::Array {
            elem, elem_name, ..
        }) = self.types.get(tn).cloned()
        else {
            return None;
        };
        self.const_agg_rows(e, elem.max(1), elem_name, dims, dir_down, env)
    }

    fn const_agg_rows(
        &mut self,
        e: &SyntaxNode,
        elem: usize,
        elem_name: Option<String>,
        dims: &[(i64, usize)],
        dir_down: bool,
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let (lo, n) = dims[0];
        let n = n.max(1);
        if dims.len() == 1 {
            return self.array_aggregate_specs(
                e,
                n,
                elem,
                elem_name,
                AggRange { lo, dir_down },
                env,
            );
        }
        let kids = real_children(e);
        let scan = self.array_agg_scan(&kids, env)?;
        if !scan.named.is_empty()
            || !scan.dyn_named.is_empty()
            || scan.others.is_some()
            || scan.positional.len() != n
        {
            return None;
        }
        let mut parts = Vec::with_capacity(n);
        for &pi in scan.positional.iter() {
            let row = kids[pi].clone();
            parts.push(self.const_agg_rows(
                &row,
                elem,
                elem_name.clone(),
                &dims[1..],
                dir_down,
                env,
            )?);
        }
        Some(Expr::Concat(parts))
    }
}
