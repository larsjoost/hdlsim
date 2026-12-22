//! Bounds of `name'range`-family attributes in for-loop discrete ranges:
//! the range attribute callee parse, shape-bound formals, flat slots,
//! recorded/type dims. Split from `loops.rs` (standards ratchet).

use super::*;

impl<'a> Lower<'a> {
    /// Bounds of `name'range` / `name'reverse_range` inside a discrete
    /// range (optionally dimension-suffixed, `name'range(2)`, 1-based):
    /// flat-slot runtime bounds for a subprogram formal (a formal's slot
    /// is runtime-shaped by the call's actuals, even when its id aliases a
    /// memory-backed flat signal's id), else the object's/type's dims,
    /// else the memory depth of a materialized array constant. `None`
    /// falls through to the discrete-range expression form.
    /// Shape-bound formal's per-dimension bounds (`name'range(d)`, 1-based
    /// `d`): the callee's hidden (lo, size) slots, oriented per `reverse`.
    fn formal_dim_bounds(&self, bn: &str, reverse: bool, dim: usize) -> Option<(Expr, Expr, bool)> {
        let id = self.object_id(bn)?;
        let dims = self.formal_dims.get(&id)?;
        let (lo, n) = dims.get(dim - 1)?;
        let lo_e = Expr::Sig(*lo);
        let hi_e = Expr::Bin {
            op: BinOp::Sub,
            l: Box::new(Expr::Bin {
                op: BinOp::Add,
                l: Box::new(lo_e.clone()),
                r: Box::new(Expr::Sig(*n)),
            }),
            r: Box::new(Expr::Lit(Value::from_u64(32, 1))),
        };
        Some(if reverse {
            (hi_e, lo_e, true)
        } else {
            (lo_e, hi_e, false)
        })
    }

    fn field_range_dim(&self, bn: &str) -> Option<(i64, usize, bool)> {
        let (lo, ew, w, asc) = self.field_array_shape(bn)?;
        Some((lo, (w / ew.max(1)).max(1) as usize, asc.unwrap_or(true)))
    }

    /// Declared range direction of `bn`: `sig_asc` for signals, the type's
    /// `asc` for array types. Defaults to ascending when unknown.
    fn range_ascending(&self, bn: &str) -> bool {
        if let Some((_, _, asc)) = self.field_range_dim(bn) {
            return asc;
        }
        self.object_id(bn)
            .and_then(|id| self.sig_asc.get(&id).map(|&(_, a)| a))
            .or_else(|| {
                self.types.get(&bn.to_ascii_lowercase()).and_then(|t| {
                    if let TypeInfo::Array { asc, .. } = t {
                        *asc
                    } else {
                        None
                    }
                })
            })
            .unwrap_or(true)
    }

    /// The dims a `name'range(d)` fold resolves against: the object's
    /// recorded `sig_dims`, else its recorded type mark's array dims (`g :
    /// OUT grid_t` names the object, not the type — a fully-constrained
    /// formal's dims come from its declared type even when no shape bind
    /// allocated slots), else the bare-name type lookup.
    fn attr_range_dims_by_name(&self, bn: &str) -> Option<Vec<(i64, usize)>> {
        if let Some((lo, n, _)) = self.field_range_dim(bn) {
            return Some(vec![(lo, n)]);
        }
        self.object_id(bn)
            .and_then(|id| self.sig_dims.get(&id).cloned())
            .or_else(|| {
                self.object_id(bn)
                    .and_then(|id| self.sig_type.get(&id).cloned())
                    .and_then(|tn| self.types.get(&tn))
                    .and_then(|t| match t {
                        TypeInfo::Array { dims, .. } => Some(dims.clone()),
                        _ => None,
                    })
            })
            .or_else(|| {
                self.types.get(&bn.to_ascii_lowercase()).and_then(|t| {
                    if let TypeInfo::Array { dims, .. } = t {
                        Some(dims.clone())
                    } else {
                        None
                    }
                })
            })
    }

    pub(super) fn for_range_attr_bounds(
        &self,
        bn: &str,
        reverse: bool,
        dim: usize,
    ) -> Option<(Expr, Expr, bool)> {
        if dim > 0 {
            if let Some(bounds) = self.formal_dim_bounds(bn, reverse, dim) {
                return Some(bounds);
            }
        }
        // Flat slot (function formal, unsized signal): runtime bounds
        // from the bound value's width.
        if dim == 0 {
            if let Some((lo, hi)) = self.object_id(bn).and_then(|id| self.flat_slot_range(id)) {
                return Some((lo, hi, false));
            }
        }
        let dims = self.attr_range_dims_by_name(bn);
        let dim_idx = if dim == 0 { 0 } else { dim - 1 };
        if let Some(&(lo, n)) = dims.as_ref().and_then(|d| d.get(dim_idx)) {
            let hi = lo + n as i64 - 1;
            let ascending = self.range_ascending(bn);
            let (a, b, dt) = if reverse {
                (hi, lo, true)
            } else if ascending {
                (lo, hi, false)
            } else {
                (hi, lo, true)
            };
            return Some((
                Expr::Lit(Value::from_u64(32, a as u64)),
                Expr::Lit(Value::from_u64(32, b as u64)),
                dt,
            ));
        }
        // Memory-backed object without dims (materialized array constant
        // of an unconstrained type): the count is the memory depth;
        // hidden consts pack element 0 at the top → 0 to depth-1.
        if let Some(depth) = self
            .object_id(bn)
            .and_then(|id| self.mems.get(&id).copied())
            .filter(|&d| d > 0)
        {
            return Some((
                self.zero_lit(),
                Expr::Lit(Value::from_u64(32, depth as u64 - 1)),
                false,
            ));
        }
        // Constant/generic with a recorded decl shape (objects.rs).
        self.const_obj_range_bounds(bn, reverse, dim_idx)
    }

    /// The `s'range` / `s'reverse_range` callee of a for-loop range, with a
    /// dimension suffix when the Attr is wrapped in a Call (`s'range(2)`,
    /// 1-based; the bare form is dim 0 = the first dimension). Returns
    /// (base name, reverse, dim). Non-range callees return `None`.
    pub(super) fn range_attr_callee(&self, k: &SyntaxNode) -> Option<(String, bool, usize)> {
        let (name_node, attr_node, dim_node) = match k.kind() {
            SyntaxKind::Attr => {
                let ak = real_children(k);
                let name = ak.iter().find(|c| c.kind() == SyntaxKind::Name).cloned();
                let attr = ak.iter().rfind(|c| c.kind() == SyntaxKind::Ident).cloned();
                (name, attr, None)
            }
            SyntaxKind::Call => {
                let ck = real_children(k);
                let at = ck.iter().position(|c| c.kind() == SyntaxKind::Attr)?;
                let ak = real_children(&ck[at]);
                let name = ak.iter().find(|c| c.kind() == SyntaxKind::Name).cloned();
                let attr = ak.iter().rfind(|c| c.kind() == SyntaxKind::Ident).cloned();
                // The dimension suffix is the first expression child after
                // the Attr (the Attr itself is an expression node —
                // starting the scan at it would return the Attr).
                let dim = ck
                    .iter()
                    .skip(at + 1)
                    .find(|c| is_expr_node(c.kind()))
                    .cloned();
                (name, attr, dim)
            }
            _ => return None,
        };
        let attr = self.kw(&attr_node?);
        let reverse = if attr == "reverse_range" {
            true
        } else if attr == "range" {
            false
        } else {
            return None;
        };
        let name = self.text(&name_node?);
        let dim = match dim_node {
            None => 0,
            Some(d) => self.text(&d).trim().parse::<usize>().ok()?.max(1),
        };
        Some((name, reverse, dim))
    }
}
