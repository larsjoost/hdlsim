//! Subprogram local declarations: width resolution, per-call init
//! lowering, and slot registration for `variable`/`constant` locals of
//! functions and procedures. Split out of `vhdl_lower/subprogram.rs` to
//! keep both modules at their standards baseline; child of
//! `vhdl_lower`, same visibility as the other `Lower` impl blocks.

use super::slots::FnLocalDecls;
use super::*;

impl<'a> Lower<'a> {
    /// Map a slot's declared type name to its record/elem-record/protected
    /// entries, so `x.field` member selects resolve over formals and locals
    /// alike. Only names present in `types` get entries; a slot whose type
    /// is neither record, array-of-record, nor protected is left untouched.
    /// Resolve a subprogram local's declared width: `resolve_type`, then an
    /// unconstrained array mark with a static constraint
    /// (`register_definition_array_t(0 to 63)`) multiplies in the element
    /// count — resolve_type returns the bare element width, but the local's
    /// per-element addressing needs the full extent. A width expression
    /// referencing subprogram formals (`variable s : string(1 to size)`)
    /// can't fold at registration — formals have no values yet — so the
    /// recorded width is a fallback and the expression is const-evaled per
    /// call. Only array-like types qualify for `dyn_w`: a record's flat
    /// width is the sum of its fields, and a record-element constraint
    /// (`t_node(name(1 to n))`) selects field ranges — lowering its element
    /// name as an identifier would misfire E0401.
    pub(in crate::vhdl_lower) fn resolve_fn_local_width(
        &mut self,
        tmark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        span: Span,
        dyn_inits: &HashMap<SigId, Expr>,
    ) -> (usize, bool, bool, Option<Expr>) {
        let (w, signed, _, real) = match tmark {
            Some(tm) => self.resolve_type(tm, constraint, span),
            None => (32, false, None, false),
        };
        let w = match (tmark, constraint) {
            (Some(tm), Some(c))
                if matches!(
                    self.types.get(&self.kw(tm)),
                    Some(TypeInfo::Array { dims, .. }) if dims.is_empty()
                ) && !self.text(c).contains("<>")
                    && self.constraint_folds(c) =>
            {
                w.max(1) * self.constraint_width(c).max(1)
            }
            _ => w,
        };
        let dyn_w = match (tmark, constraint) {
            (Some(tm), Some(c))
                if self.constraint_shapes_width(tm)
                    && !self.text(c).contains("<>")
                    && !self.constraint_folds(c) =>
            {
                Some(self.dyn_width_expr(tm, c, dyn_inits))
            }
            _ => None,
        };
        (w, signed, real, dyn_w)
    }

    /// Lower a subprogram local's per-call initializer (`variable v :
    /// integer := 0;` — subprogram variables are re-initialized per call,
    /// so it is prepended to the body like a dynamic local constant). A
    /// string target's `(others => ' ')` replicate must cover the whole
    /// object (see `agg_target_w`); a dynamic-width local re-derives the
    /// replicate count from the dynamic width expression (the generic
    /// lowering baked the fallback width).
    fn lower_fn_local_init(
        &mut self,
        dk: &[SyntaxNode],
        colon: usize,
        tmark: Option<&SyntaxNode>,
        w: usize,
        dyn_w: &Option<Expr>,
    ) -> Option<Expr> {
        let init_node = dk[colon + 1..]
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=")
            .and_then(|e| {
                dk[colon + 1 + e + 1..]
                    .iter()
                    .find(|k| is_expr_node(k.kind()))
                    .cloned()
            });
        let mut init_ex = init_node.as_ref().map(|node| {
            let saved_w = self.agg_target_w;
            let saved_str = self.str_ctx;
            // A string-typed local's initializer lowers alphabet literals as
            // text (`VARIABLE s : string(1 TO 2) := "--"` is 16 bits of
            // ASCII, not 2 std_logic bits).
            let is_str = tmark.is_some_and(|tm| self.string_typed(tm));
            if is_str {
                self.str_ctx = true;
                if node.kind() == SyntaxKind::Aggregate {
                    self.agg_target_w = Some(w);
                }
            }
            let ex = self.lower_expr(node, &self.consts.clone());
            self.str_ctx = saved_str;
            self.agg_target_w = saved_w;
            ex
        });
        if let (Some(wexpr), Some(node)) = (dyn_w, &init_node) {
            if let Some(ex) = self.dyn_others_init(node, wexpr) {
                init_ex = Some(ex);
            }
        }
        init_ex
    }

    /// Lower one `variable` declarative item of a subprogram: slot its
    /// names, resolve the width (with static array-constraint expansion and
    /// dynamic-constraint fallback), register shapes/dyn mappings, and queue
    /// the per-call initializer. Subprogram locals are flat values, never
    /// mems. Malformed decls (no `:`) are skipped.
    /// LRM default of an un-initialized subprogram local: the leftmost
    /// scalar value (enumerated = position 0, boolean = FALSE), per-field
    /// defaults for records. Dynamic-width locals keep the X fill (the
    /// default cannot be static).
    fn fn_local_default_init(
        &mut self,
        fd: &mut FnLocalDecls,
        id: SigId,
        tmark: Option<&SyntaxNode>,
        w: usize,
        static_width: bool,
    ) {
        if !static_width {
            return;
        }
        // Range-constrained local subtypes keep the X fill for now: the
        // caller does not thread the constraint node here.
        if let Some(def) = self.lrm_default_init(tmark, None, w, None) {
            fd.pending_const_inits.push((id, Expr::Lit(def)));
        }
    }

    pub(in crate::vhdl_lower) fn lower_fn_local_variable(
        &mut self,
        d: &SyntaxNode,
        fd: &mut FnLocalDecls,
    ) {
        let dk = real_children(d);
        let Some(colon) = dk
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")
        else {
            return;
        };
        let names: Vec<String> = dk[..colon]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k))
            .collect();
        let tmark = dk[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Name);
        let constraint = dk[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Range);
        let (w, signed, real, dyn_w) =
            self.resolve_fn_local_width(tmark, constraint, d.span(), &fd.dyn_const_inits);
        let init_ex = self.lower_fn_local_init(&dk, colon, tmark, w, &dyn_w);
        // A runtime-constrained array local records its per-dimension
        // (lo, size) expressions so multi-dimensional element addressing in
        // the body folds flat through them (slot_type_fold).
        let dim_pairs = if dyn_w.is_some() {
            self.fn_local_dim_pairs(constraint, &fd.dyn_const_inits)
        } else {
            Vec::new()
        };
        for n in names {
            self.register_fn_local_slot(
                fd, n, tmark, constraint, w, signed, real, &dyn_w, &init_ex, &dim_pairs,
            );
        }
    }

    /// `(s'range)` constraint over a shape-bound formal `s`: returns
    /// `(s'slot-id, (lo, asc) hidden-slot ids)` so the caller can route the
    /// constrained local's element addressing through the formal's hidden
    /// slots. `None` when the constraint is not a bare attribute range, the
    /// base name does not resolve in this scope, or the base is not
    /// shape-bound.
    fn attr_range_formal_slots(
        &self,
        constraint: Option<&SyntaxNode>,
    ) -> Option<(SigId, (SigId, SigId))> {
        let c = constraint?;
        let r = real_children(c)
            .into_iter()
            .find(|k| k.kind() == SyntaxKind::Range)
            .unwrap_or_else(|| c.clone());
        let txt = self.text(&r).trim().to_ascii_lowercase();
        // An optional trailing dimension parameter (`s'range(2)`) selects
        // one dimension of a multi-dimensional base — same parse as the
        // width fold's `dyn_attr_length`.
        let (head, dim) = match txt.rfind('(') {
            Some(open) if txt.ends_with(')') => {
                let inner = txt[open + 1..txt.len() - 1].trim();
                match inner.parse::<usize>() {
                    Ok(d) if d >= 1 => (&txt[..open], d - 1),
                    _ => (&txt[..], 0),
                }
            }
            _ => (&txt[..], 0),
        };
        let base = head.strip_suffix("'range")?;
        let &base_id = self.names.get(base)?;
        // Dim 0 keeps the main (lo, asc) pair; a later dimension reads the
        // base's per-dim lo slot (bound per call by `fill_hidden`), paired
        // with the main asc — the shape machinery records one direction per
        // formal, and multi-dim formals in practice declare uniform
        // directions (the same assumption the 2-D flat fold makes).
        let slots = if dim == 0 {
            *self.formal_dyn.get(&base_id)?
        } else {
            let lo = self
                .formal_dims
                .get(&base_id)?
                .get(dim)
                .map(|&(lo, _)| lo)?;
            let asc = self.formal_dyn.get(&base_id)?.1;
            (lo, asc)
        };
        Some((base_id, slots))
    }

    /// Register one subprogram local: the slot, the scope/width/shape
    /// bookkeeping, the dynamic-width expression, and the per-call init
    /// (the explicit initializer, else the LRM default).
    #[allow(clippy::too_many_arguments)]
    fn register_fn_local_slot(
        &mut self,
        fd: &mut FnLocalDecls,
        n: String,
        tmark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        w: usize,
        signed: bool,
        real: bool,
        dyn_w: &Option<Expr>,
        init_ex: &Option<Expr>,
        dim_pairs: &[(Expr, Expr)],
    ) {
        let id = fd.slots.len() as SigId;
        // This scope's slot extent grows with its locals — keep the
        // open-scope record current so a nested subprogram's stale-entry
        // drop skips these ids too.
        if let Some(extent) = self.fn_open_slot_lens.last_mut() {
            *extent = (*extent).max(id as usize + 1);
        }
        if let Some(tm) = &tmark {
            fd.local_types.push((n.clone(), self.kw(tm)));
            // A record local whose fields include reals: record the real
            // fields' bit ranges so the runtime decodes field slices as
            // IEEE-754 (the same rule record formals follow).
            let rr = self.formal_real_ranges(&self.kw(tm), w);
            if !rr.is_empty() {
                fd.local_real_ranges.push((id, rr));
            }
        }
        fd.slots.push((n.clone(), w));
        self.names.insert(n.clone(), id);
        // Declare-time record typing (see `map_slot_records_one`): a later
        // declarative item can select this local's fields before the map
        // pass runs.
        if let Some(tm) = &tmark {
            let tn = self.kw(tm);
            self.map_slot_records_one(id, &tn);
        }
        self.sig_signed.insert(id, signed);
        self.sig_width.insert(id, w);
        self.record_obj_shape(id, tmark, constraint);
        // A local whose constraint is a shape-bound formal's attribute
        // range (`v : bit_vector (s'range)`) shares the formal's hidden
        // shape slots: its element order follows the actual's direction,
        // exactly like the formal's own addressing. Without the bind the
        // remap falls back to raw low-aligned addressing and the function
        // returns a reversed vector (the stdlib `to_bitvector` return).
        if let Some((base, (lo, asc))) = self.attr_range_formal_slots(constraint) {
            self.formal_dyn.insert(id, (lo, asc));
            self.formal_dims.insert(id, self.formal_dims[&base].clone());
        }
        if let Some(wexpr) = &dyn_w {
            fd.dyn_locals.push((id, wexpr.clone()));
            // The addressing remaps must size slices from the
            // per-call width, not the registration fallback.
            self.sig_dynw.insert(id, wexpr.clone());
            if !dim_pairs.is_empty() {
                self.fn_local_dims.insert(id, dim_pairs.to_vec());
            }
        }
        if let Some(ex) = &init_ex {
            fd.pending_const_inits.push((id, ex.clone()));
        } else {
            Self::fn_local_default_init(self, fd, id, tmark, w, dyn_w.is_none());
        }
        fd.locals.push(SignalIr {
            name: n,
            width: w,
            kind: if real { SigKind::Real } else { SigKind::Wire },
            init: None,
            mem: None,
            signed,
            origin: crate::ir::SignalOrigin::Normal,
            res_fn: None,
            dims: Vec::new(),
        });
    }
}
