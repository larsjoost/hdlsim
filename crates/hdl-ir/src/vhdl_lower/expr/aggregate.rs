//! VHDL aggregate lowering: positional/`others` array aggregates and record
//! aggregates with typed field folding (nested record/array aggregates keep
//! their layout instead of degrading to X). Split out of `expr.rs` to keep
//! every function at its standards baseline; `typed_record_aggregate` and
//! `array_aggregate_specs` are also called from `decls.rs` and `aggregate.rs`
//! (initializers) through same-visibility wrappers on `expr.rs`.

use super::*;
use crate::vhdl_lower::sigmaps::{enum_char_pos, enum_char_pos_disabled};

/// Static bit width of a lowered expression, when the shape determines it:
/// literals, resizes, replicates over a literal count, and concats. Used to
/// size an `(others => x)` replicate by the element value's own width when
/// the element is not a plain literal (a nested others-replicate folds to a
/// `Replicate`, not a `Lit`).
fn static_expr_width(e: &Expr) -> Option<usize> {
    match e {
        Expr::Lit(v) => Some(v.width().max(1)),
        Expr::Resize { width, .. } => Some(*width),
        Expr::Replicate { count, e } => {
            let c = match count.as_ref() {
                Expr::Lit(v) => v.to_u64()? as usize,
                _ => return None,
            };
            Some(c.checked_mul(static_expr_width(e)?)?)
        }
        Expr::Concat(parts) => parts.iter().map(static_expr_width).sum::<Option<usize>>(),
        _ => None,
    }
}

/// Classified array-aggregate elements: named index choices (choice value,
/// value-node index), positional value indexes, and the `others` value index.
pub(in crate::vhdl_lower) struct AggScan {
    pub(in crate::vhdl_lower) named: Vec<(i64, usize)>,
    pub(in crate::vhdl_lower) positional: Vec<usize>,
    others: Option<usize>,
}

/// Placement range of an aggregate fold: the target's true low bound and
/// its direction (`dir_down` = descending constraint).
pub(in crate::vhdl_lower) struct AggRange {
    pub(in crate::vhdl_lower) lo: i64,
    pub(in crate::vhdl_lower) dir_down: bool,
}

/// Shape of a constant array aggregate: the element count (`None` when the
/// count does not resolve), the aggregate's low bound, and the per-dim dims
/// of a multi-dim positional aggregate.
pub(in crate::vhdl_lower) struct ConstAggShape {
    pub(in crate::vhdl_lower) n: Option<usize>,
    pub(in crate::vhdl_lower) lo: i64,
    pub(in crate::vhdl_lower) mdims: Option<Vec<(i64, usize)>>,
}

impl<'a> Lower<'a> {
    /// True when the element at `kids[i]` is followed by the `=>`
    /// association arrow (a choice, not a positional value).
    fn is_assoc_arrow(&self, kids: &[SyntaxNode], i: usize) -> bool {
        kids.get(i + 1)
            .map(|p| p.kind() == SyntaxKind::Punct && self.text(p) == "=")
            .unwrap_or(false)
            && kids
                .get(i + 2)
                .map(|p| p.kind() == SyntaxKind::Punct && self.text(p) == ">")
                .unwrap_or(false)
    }

    pub(super) fn lower_aggregate(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        width: usize,
    ) -> Expr {
        // `(others => x)` → replicate x; `(a, b, c)` → concat.
        let kids = real_children(e);
        if kids.iter().any(|k| k.kind() == SyntaxKind::Others) {
            return self.others_replicate(&kids, env, width);
        }
        // Positional values only: a choice followed by `=>` is an association
        // name, not a value (record-typed targets use lower_record_aggregate).
        let mut parts: Vec<Expr> = Vec::new();
        let mut i = 0;
        while i < kids.len() {
            let k = &kids[i];
            if is_expr_node(k.kind()) && !self.is_assoc_arrow(&kids, i) {
                parts.push(self.lower_expr(k, env));
            }
            i += 1;
        }
        Expr::Concat(parts)
    }

    /// `(others => x)` → replicate the value by elements: a character value
    /// (`' '`) is 8 bits, a std_logic value 1 — the target `width` is total
    /// bits, so the count is width / element width.
    fn others_replicate(
        &mut self,
        kids: &[SyntaxNode],
        env: &HashMap<String, Value>,
        width: usize,
    ) -> Expr {
        let val = kids.iter().rev().find(|k| is_expr_node(k.kind()));
        match val {
            Some(v) => {
                // The inner element lowers WITHOUT the array target's width:
                // a nested aggregate (`(others => (others => '0'))`) has its
                // own element subtype, and inheriting the outer total would
                // size its replicate by the outer width.
                let saved_inner_w = self.agg_target_w.take();
                let inner = self.lower_expr(v, env);
                self.agg_target_w = saved_inner_w;
                let iw = match &inner {
                    Expr::Lit(v) => v.width().max(1),
                    // A nested others-replicate (or any const-shaped inner)
                    // is not a Lit: count from its own static width, or the
                    // count below degenerates to width/1.
                    _ => static_expr_width(&inner).unwrap_or(1).max(1),
                };
                Expr::Replicate {
                    count: Box::new(Expr::Lit(Value::from_u64(32, (width / iw).max(1) as u64))),
                    e: Box::new(inner),
                }
            }
            None => Expr::Lit(Value::x(width.max(1))),
        }
    }

    /// Lower an aggregate against a record type `tn`, recursing into
    /// aggregate-typed fields with their own types (nested record/array
    /// aggregates keep their layout instead of degrading to X). Falls back
    /// to plain `lower_expr` per field when a field is not itself an
    /// aggregate of an aggregate type — so behavior matches
    /// [`Self::lower_record_aggregate`] for scalar fields.
    pub(super) fn typed_record_aggregate(
        &mut self,
        e: &SyntaxNode,
        tn: &str,
        fields: &[(String, usize, usize)],
        env: &HashMap<String, Value>,
    ) -> Expr {
        let kids = real_children(e);
        self.record_agg_kids(&kids, tn, fields, env)
    }

    /// Record-aggregate fold over an explicit element-child list — shared by
    /// [`Self::typed_record_aggregate`] (an `Aggregate` node whose
    /// children are the elements) and the qualified-record path (the parser
    /// folds `T'(field => v, …)` directly into the `Qualified` node, so the
    /// element children must be pre-extracted).
    pub(super) fn record_agg_kids(
        &mut self,
        kids: &[SyntaxNode],
        tn: &str,
        fields: &[(String, usize, usize)],
        env: &HashMap<String, Value>,
    ) -> Expr {
        let (named, positional) = self.record_agg_scan(kids);
        let others = named.iter().find(|(n, _)| n == "others").map(|(_, v)| *v);
        let mut parts: Vec<Expr> = Vec::new();
        for (fi, (fname, _, fw)) in fields.iter().enumerate() {
            let vi = named
                .iter()
                .find(|(n, _)| n == fname)
                .map(|(_, v)| *v)
                .or(others);
            let raw = match vi {
                Some(vi) => {
                    let vnode = &kids[vi];
                    let fty = self
                        .rec_field_ty
                        .get(&(tn.to_string(), fname.clone()))
                        .cloned();
                    self.lower_typed_field(vnode, fty.as_deref(), *fw, env)
                }
                None => positional
                    .get(fi)
                    .map(|&pi| self.lower_expr(&kids[pi], env))
                    .unwrap_or_else(|| Expr::Lit(Value::x(*fw))),
            };
            parts.push(Expr::Resize {
                e: Box::new(raw),
                width: *fw,
                signed: false,
            });
        }
        Expr::Concat(parts)
    }

    /// Split record-aggregate elements into named `field => value`
    /// associations (field name lowercased, value index) and positional
    /// value indexes, in source order.
    fn record_agg_scan(&self, kids: &[SyntaxNode]) -> (Vec<(String, usize)>, Vec<usize>) {
        let mut named: Vec<(String, usize)> = Vec::new();
        let mut positional: Vec<usize> = Vec::new();
        let mut i = 0;
        while i < kids.len() {
            let k = &kids[i];
            if self.is_assoc_arrow(kids, i) {
                named.push((self.text(k).to_ascii_lowercase(), i + 3));
                i += 4;
            } else {
                if is_expr_node(k.kind()) {
                    positional.push(i);
                }
                i += 1;
            }
        }
        (named, positional)
    }

    /// Lower one aggregate element/field value against its type: nested
    /// aggregates of record/array types recurse (typed layout); everything
    /// else lowers normally. `fw` is the target width for the fallback
    /// X-literal. `constraint` (decl-site range) supplies the array length
    /// and low bound when the value is an array aggregate.
    pub(super) fn lower_typed_field(
        &mut self,
        vnode: &SyntaxNode,
        fty: Option<&str>,
        fw: usize,
        env: &HashMap<String, Value>,
    ) -> Expr {
        // Enum-typed elements fold char literals to their declaration-order
        // position BEFORE the aggregate-only guard — a char literal is not
        // an Aggregate node, and the generic lowering turns it into a
        // std_logic metabit or 8-bit ASCII (not the enum position).
        if let Some(tn) = fty {
            if let Some(TypeInfo::Enum(lits)) = self.types.get(tn).cloned() {
                if let Some(v) = self.typed_enum_element(vnode, &lits, fw, tn, env) {
                    return v;
                }
            }
        }
        if vnode.kind() != SyntaxKind::Aggregate {
            return self.lower_expr(vnode, env);
        }
        let Some(tn) = fty else {
            return self.lower_expr(vnode, env);
        };
        match self.types.get(tn).cloned() {
            Some(TypeInfo::Record { .. }) => {
                let fields = self.record_fields_of_type(tn);
                if fields.is_empty() {
                    return self.lower_expr(vnode, env);
                }
                self.typed_record_aggregate(vnode, tn, &fields, env)
            }
            Some(TypeInfo::Array { elem, .. }) => {
                let (n, lo) = self.array_agg_len(fw, elem);
                match n {
                    Some(n) => self
                        .lower_array_aggregate(
                            vnode,
                            tn,
                            n,
                            AggRange {
                                lo,
                                dir_down: false,
                            },
                            env,
                        )
                        .unwrap_or_else(|| self.lower_expr(vnode, env)),
                    None => self.lower_expr(vnode, env),
                }
            }
            _ => self.lower_expr(vnode, env),
        }
    }

    /// Shape (per-dimension (low, size), nesting order) of a positional
    /// aggregate initializer against an UNCONSTRAINED array type, from
    /// the aggregate's own nesting. The type-derived `array_agg_len` n is
    /// wrong here: the resolved width of an enum array is its element
    /// width (n collapses to 1) and of a 2-D type its cell width (n is
    /// the cell count, not the row count) — the slots path then rejects
    /// the aggregate (`j >= n`) and the generic fallback packs char
    /// literals as metabits/ASCII. Only a clean positional aggregate
    /// takes this shape; named/others keep the legacy `array_agg_len`
    /// path. `None` falls back to it.
    pub(crate) fn positional_agg_dims(
        &mut self,
        e: &SyntaxNode,
        tn: &str,
    ) -> Option<Vec<(i64, usize)>> {
        let Some(TypeInfo::Array { ndims, .. }) = self.types.get(tn).cloned() else {
            return None;
        };
        let scan = self.array_agg_scan(&real_children(e), &HashMap::new())?;
        if !scan.named.is_empty() || scan.others.is_some() || scan.positional.is_empty() {
            return None;
        }
        self.nested_agg_dims(e, ndims)
    }

    /// Positional multi-dimensional aggregate (2-D+ table constant):
    /// lower each outer row recursively as a 1-D aggregate and concat
    /// rows (row-major, first row at the MSB end — the `i0 * n1 + i1`
    /// index math). The generic slot path Resize-truncates each row to
    /// the CELL width (`Array.elem`), keeping only each row's last cell.
    /// `dims` = per-dimension (low, size) in nesting order. `None` keeps
    /// the generic path.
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

    /// Named/others array aggregate over a type with no textual decl
    /// constraint: LRM 9.3.3.1 — the aggregate's bounds come from its
    /// index choices, so the choice extent (min..max named index) sizes
    /// the value and places every named element at `iv - lo`; `others`
    /// fills the gaps. Row-typed elements recurse through
    /// [`Self::lower_typed_field`]'s Array arm, so 2-D named tables
    /// (`2 => (0, 0, 2, 1), 8 => (8, 6, 5, 4)`) place whole rows.
    /// Positional choices start at the index subtype's left bound, which
    /// an unconstrained subtype does not resolve, so any positional
    /// choice keeps the constraint/nesting-derived paths. `None` falls
    /// back to them.
    pub(crate) fn const_agg_choices(
        &mut self,
        e: &SyntaxNode,
        tn: &str,
        elem: usize,
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let Some(TypeInfo::Array {
            elem_name, dims, ..
        }) = self.types.get(tn).cloned()
        else {
            return None;
        };
        // A type whose index range is already fixed (a constrained type
        // mark, e.g. an enum-indexed `array (field_id) of …`) takes its
        // bounds from the type, not from the choices — the constraint- and
        // type-derived paths below place named/others aggregates correctly
        // there.
        if dims.iter().any(|d| d.1 > 0) {
            return None;
        }
        // Speculative scan: choices that fold as integers (or fail to —
        // the caller then falls back to the constraint/type-derived paths)
        // must not leak diagnostics; a record aggregate's field name is
        // not an identifier in scope (the LCS-2016-099 corpus file).
        self.suppress_err += 1;
        let scan = self.array_agg_scan(&real_children(e), env);
        self.suppress_err -= 1;
        let scan = scan?;
        if scan.named.is_empty() || !scan.positional.is_empty() {
            return None;
        }
        let lo = scan.named.iter().map(|(iv, _)| *iv).min()?;
        let hi = scan.named.iter().map(|(iv, _)| *iv).max()?;
        let n = (hi - lo + 1).max(1) as usize;
        self.array_aggregate_specs(
            e,
            n,
            elem,
            elem_name,
            AggRange {
                lo,
                dir_down: false,
            },
            env,
        )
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
        if !scan.named.is_empty() || scan.others.is_some() || scan.positional.len() != n {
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

    /// Lower an enum-typed aggregate slot: a char literal folds to its
    /// declaration-order position (the generic lowering treats `'0'/'1'`
    /// as 1-bit std_logic and any other char as 8-bit ASCII — wrong for
    /// every other enum); a nested row aggregate (a 2-D table's rows
    /// typed by the scalar enum OF-type) lowers as a typed aggregate of
    /// the enum, its length from the row's own positional shape. The
    /// std_logic alphabet, bit, and `character` keep their metabit/ASCII
    /// lowering. `None` keeps the generic path.
    fn typed_enum_element(
        &mut self,
        vnode: &SyntaxNode,
        lits: &[String],
        elem: usize,
        tn: &str,
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        if enum_char_pos_disabled(lits) {
            return None;
        }
        let t = self.text(vnode);
        if t.len() == 3 && t.starts_with('\'') && t.ends_with('\'') {
            let pos = enum_char_pos(lits, &t)?;
            return Some(Expr::Lit(Value::from_u64(elem.max(1), pos as u64)));
        }
        if vnode.kind() != SyntaxKind::Aggregate {
            return None;
        }
        let kids = real_children(vnode);
        let scan = self.array_agg_scan(&kids, env)?;
        let named_len = scan
            .named
            .iter()
            .map(|(iv, _)| *iv as usize + 1)
            .max()
            .unwrap_or(0);
        let n = scan.positional.len().max(named_len);
        if n == 0 {
            return None;
        }
        self.array_aggregate_specs(
            vnode,
            n,
            elem,
            Some(tn.to_string()),
            AggRange {
                lo: 0,
                dir_down: false,
            },
            env,
        )
    }

    pub(super) fn array_aggregate_specs(
        &mut self,
        e: &SyntaxNode,
        n: usize,
        elem: usize,
        elem_name: Option<String>,
        rng: AggRange,
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let elem = elem.max(1);
        let kids = real_children(e);
        let scan = self.array_agg_scan(&kids, env)?;
        let others = scan.others;
        // src[j] = source position j (concat position 0 = MSB). A
        // positional element j is the j-th association from the left in
        // every direction. A named element `iv` sits `d = iv - lo` steps
        // from the low bound — its storage bit — at source position n-1-d
        // for `downto` and d for `to`; `lo` must be the low bound.
        let mut src: Vec<Option<usize>> = vec![None; n];
        for (iv, vi) in &scan.named {
            let d = iv - rng.lo;
            if d < 0 || d as usize >= n {
                return None; // choice outside the constraint: legacy path
            }
            let j = if rng.dir_down {
                n - 1 - d as usize
            } else {
                d as usize
            };
            src[j] = Some(*vi);
        }
        for (j, &pi) in scan.positional.iter().enumerate() {
            if j >= n {
                return None; // too many positionals: legacy path
            }
            src[j] = Some(pi);
        }
        let mut parts: Vec<Expr> = Vec::with_capacity(n);
        for slot in src.iter() {
            let raw = match slot.or(others) {
                Some(vi) => {
                    let vnode = kids[vi].clone();
                    self.lower_typed_field(&vnode, elem_name.as_deref(), elem, env)
                }
                None => Expr::Lit(Value::x(elem)),
            };
            parts.push(Expr::Resize {
                e: Box::new(raw),
                width: elem,
                signed: false,
            });
        }
        Some(Expr::Concat(parts))
    }

    /// Classify array-aggregate elements: named index choices (constant-
    /// folded; `None` on an unresolvable choice), positional values, and
    /// the `others` value index.
    pub(crate) fn array_agg_scan(
        &mut self,
        kids: &[SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> Option<AggScan> {
        let mut named: Vec<(i64, usize)> = Vec::new();
        let mut positional: Vec<usize> = Vec::new();
        let mut others: Option<usize> = None;
        let mut i = 0;
        while i < kids.len() {
            let k = &kids[i];
            if self.is_assoc_arrow(kids, i) {
                if k.kind() == SyntaxKind::Others {
                    others = Some(i + 3);
                } else if is_expr_node(k.kind()) {
                    let cex = self.lower_expr(k, env);
                    let iv = self
                        .ce_env(&cex, env)
                        .and_then(|v| v.to_u64())
                        .map(|v| v as i64)?;
                    named.push((iv, i + 3));
                }
                i += 4;
            } else {
                if is_expr_node(k.kind()) {
                    positional.push(i);
                }
                i += 1;
            }
        }
        Some(AggScan {
            named,
            positional,
            others,
        })
    }
}
