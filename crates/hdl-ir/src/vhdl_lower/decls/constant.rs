//! Constant-declaration lowering: module/package-level constants with
//! aggregate-typed initializers (record/array/vector placement over the
//! decl constraint), fold binding, and the unfolded (X) fallback. Split out
//! of `decls.rs` to keep every function at its standards baseline.

use super::*;
use crate::vhdl_lower::sigmaps::{enum_char_pos, enum_char_pos_disabled};

/// Parsed header of a `constant name(s) : mark [range] := init;`
/// declaration: the declared names, the type mark, the type-part
/// constraint (the first Range before `:=`), and the initializer
/// expression (after `=` when present, else the first non-Name
/// expression — a bare generic reference).
pub(in crate::vhdl_lower) struct ConstDeclParse {
    pub(in crate::vhdl_lower) names: Vec<String>,
    pub(in crate::vhdl_lower) type_mark: Option<SyntaxNode>,
    pub(in crate::vhdl_lower) constraint: Option<SyntaxNode>,
    pub(in crate::vhdl_lower) init: Option<SyntaxNode>,
}

impl<'a> Lower<'a> {
    /// `module` is `Some` only from the architecture declarative pass —
    /// the one context where runtime-slot constants are sound (generics
    /// restored per instance, ids stabilized by `rebuild_arch_names`).
    pub(in crate::vhdl_lower) fn lower_constant_decl(
        &mut self,
        module: Option<&mut ModuleIr>,
        d: &SyntaxNode,
    ) {
        let Some(p) = self.parse_const_decl(d) else {
            return;
        };
        let env = self.consts.clone();
        let type_mark = p.type_mark.as_ref();
        let width = type_mark
            .map(|tm| self.resolve_type(tm, None, d.span()).0)
            .unwrap_or(32);
        // No initializer (`constant c : t;` — value assigned in the package
        // body): bind the name to X so uses resolve.
        let Some(init) = p.init.clone() else {
            for n in &p.names {
                Rc::make_mut(&mut self.consts)
                    .insert(n.to_ascii_lowercase(), Value::x(width.max(1)));
            }
            return;
        };
        // Inline array constraint (`constant m : matrix_t(0 to 2, 0 to 4) :=
        // …`): register the object's shape so `'length(d)`-style attributes
        // on the constant fold and index/slice addressing remaps (the
        // constraint is not part of the type mark).
        self.record_const_shapes(type_mark, p.constraint.as_ref(), &p.names);
        self.record_const_rec_layout(type_mark, p.constraint.as_ref(), &p.names);
        let want_str = type_mark.is_some_and(|tm| self.string_typed(tm));
        let saved_str = self.str_ctx;
        self.str_ctx = want_str;
        let ex = self.lower_const_init_expr(&init, type_mark, p.constraint.as_ref(), &env);
        self.str_ctx = saved_str;
        self.bind_const_type_marks(type_mark, &p.names);
        match self.ce_env(&ex, &env) {
            Some(v) => self.const_bind_folded(&v, &p.names, type_mark, &init, d),
            None => {
                let bound = match module {
                    Some(module) => self.const_bind_runtime(module, &ex, &p, d),
                    None => false,
                };
                if !bound {
                    self.const_bind_unfolded(&ex, &p.names, &init, d, width);
                }
            }
        }
    }

    /// Lower a constant's initializer expression: an enum-typed char
    /// literal folds to the literal's position, an array aggregate folds
    /// through the typed-aggregate path, everything else lowers normally.
    fn lower_const_init_expr(
        &mut self,
        init: &SyntaxNode,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        env: &Rc<HashMap<String, Value>>,
    ) -> Expr {
        if let Some(tm) = type_mark {
            if init.kind() == SyntaxKind::CharLiteral || {
                let t = self.text(init);
                t.len() == 3 && t.starts_with('\'') && t.ends_with('\'')
            } {
                return self
                    .const_enum_char(init, tm, init.span())
                    .unwrap_or_else(|| self.lower_expr(init, env));
            }
        }
        if let Some(tm) = type_mark {
            if init.kind() == SyntaxKind::Aggregate {
                return self.const_agg_expr(init, tm, constraint, env, init.span());
            }
        }
        self.lower_expr(init, env)
    }

    /// Parse a constant declaration header: names, type mark, type-part
    /// constraint, and initializer (see [`ConstDeclParse`]).
    fn parse_const_decl(&self, d: &SyntaxNode) -> Option<ConstDeclParse> {
        let kids = real_children(d);
        let colon = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")?;
        let names: Vec<String> = kids[..colon]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k))
            .collect();
        let type_mark = kids[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Name)
            .cloned();
        // The initializer follows `:=`; it may be a bare name (e.g. a generic
        // reference `constant c_w : natural := WIDTH;`), so look past the
        // `=` rather than skipping Name nodes.
        let eq = kids[colon + 1..]
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=");
        let init = match eq {
            Some(e) => kids[colon + 1 + e + 1..]
                .iter()
                .find(|k| is_expr_node(k.kind()))
                .cloned(),
            None => kids[colon + 1..]
                .iter()
                .find(|k| is_expr_node(k.kind()) && k.kind() != SyntaxKind::Name)
                .cloned(),
        };
        let constraint = kids[colon + 1..]
            .iter()
            .take_while(|k| !(k.kind() == SyntaxKind::Punct && self.text(k) == "="))
            .find(|k| k.kind() == SyntaxKind::Range)
            .cloned();
        Some(ConstDeclParse {
            names,
            type_mark,
            constraint,
            init,
        })
    }

    /// Register the declared constant's type mark in `const_types` so
    /// record-typed constant selects (`pkg_const.field`) resolve.
    fn bind_const_type_marks(&mut self, type_mark: Option<&SyntaxNode>, names: &[String]) {
        if let Some(tm) = type_mark {
            let tn = self.text(tm).to_ascii_lowercase();
            for n in names {
                self.const_types.insert(n.to_ascii_lowercase(), tn.clone());
            }
        }
    }

    /// Lower an aggregate initializer according to the constant's type
    /// mark: record fields ordered by the record, named/others choices
    /// placed over the decl constraint for array and builtin vector types.
    pub(in crate::vhdl_lower) fn const_agg_expr(
        &mut self,
        init: &SyntaxNode,
        tm: &SyntaxNode,
        constraint: Option<&SyntaxNode>,
        env: &Rc<HashMap<String, Value>>,
        span: Span,
    ) -> Expr {
        let tn = self.text(tm).to_ascii_lowercase();
        match self.types.get(&tn).cloned() {
            Some(TypeInfo::Record { .. }) => {
                let mut fields = self.record_fields_of_type(&tn);
                if fields.is_empty() {
                    self.lower_expr(init, env)
                } else {
                    if let Some(c) = constraint {
                        self.apply_record_field_constraints(&mut fields, c);
                    }
                    self.lower_typed_record_aggregate(init, &tn, &fields, env)
                }
            }
            Some(TypeInfo::Array { elem, .. }) => {
                let elem = elem.max(1);
                self.const_array_agg(init, tm, elem, constraint, env, span)
            }
            Some(TypeInfo::Vector { .. }) => self.const_vector_agg(init, &tn, constraint, env),
            _ => self.lower_expr(init, env),
        }
    }

    /// Record a constant's constrained record field layout: when the decl
    /// has a record subtype constraint (`t_rec(f(31 downto 0), …)`), store
    /// the per-field widths so `c.f` field selects slice the right bits
    /// (the unconstrained type's widths are 1 per field).
    fn record_const_rec_layout(
        &mut self,
        tm: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        names: &[String],
    ) {
        let (Some(tm), Some(c)) = (tm, constraint) else {
            return;
        };
        let tn = self.text(tm).to_ascii_lowercase();
        if !matches!(self.types.get(&tn), Some(TypeInfo::Record { .. })) {
            return;
        }
        let mut fields = self.record_fields_of_type(&tn);
        if fields.is_empty() {
            return;
        }
        self.apply_record_field_constraints(&mut fields, c);
        for n in names {
            self.const_rec_layout
                .insert(n.to_ascii_lowercase(), fields.clone());
        }
    }

    /// Width of a PartSelect's range (`a(31 downto 0)` → 32): the children
    /// after the name are Literal/Ident(downto|to)/Literal. Falls back to 1.
    fn part_select_width(&mut self, ps_kids: &[SyntaxNode]) -> usize {
        let empty = HashMap::new();
        let exprs: Vec<Expr> = ps_kids
            .iter()
            .filter(|c| c.kind() == SyntaxKind::Literal)
            .map(|c| self.lower_expr(c, &empty))
            .collect();
        let lits: Vec<i64> = exprs
            .iter()
            .filter_map(|e| self.ce_env(e, &empty).and_then(|v| v.to_i64()))
            .collect();
        if lits.len() >= 2 {
            let descending = ps_kids
                .iter()
                .any(|c| c.kind() == SyntaxKind::Ident && self.kw(c) == "downto");
            let (a, b) = (lits[0], lits[1]);
            let (low, high) = if descending { (b, a) } else { (a, b) };
            if high >= low {
                return (high - low + 1) as usize;
            }
            return 1;
        }
        lits.first().map(|&n| n.max(1) as usize).unwrap_or(1)
    }

    /// Apply record subtype field constraints (`t_rec(f(31 downto 0), …)`)
    /// to the field width/offset list: each sub-Range's PartSelect gives
    /// the field name and its range; the width overrides the unconstrained
    /// type's width (which is 1 for unconstrained vectors). Offsets are
    /// recomputed from the overridden widths.
    pub(in crate::vhdl_lower) fn apply_record_field_constraints(
        &mut self,
        fields: &mut [(String, usize, usize)],
        constraint: &SyntaxNode,
    ) {
        let kids = real_children(constraint);
        for k in &kids {
            if k.kind() != SyntaxKind::Range {
                continue;
            }
            let ps = real_children(k)
                .into_iter()
                .find(|c| c.kind() == SyntaxKind::PartSelect);
            let Some(ps) = ps else { continue };
            let ps_kids = real_children(&ps);
            let fname = ps_kids
                .iter()
                .find(|c| c.kind() == SyntaxKind::Name)
                .map(|c| self.text(c).to_ascii_lowercase());
            let Some(fname) = fname else { continue };
            let w = self.part_select_width(&ps_kids).max(1);
            if let Some(f) = fields.iter_mut().find(|(n, _, _)| n == &fname) {
                f.2 = w;
            }
        }
        let total: usize = fields.iter().map(|f| f.2).sum();
        let mut run = 0usize;
        for f in fields.iter_mut() {
            f.1 = total - run - f.2;
            run += f.2;
        }
    }

    /// Array-typed aggregate: the decl constraint gives the element count
    /// and low bound; without one the aggregate's own nesting does (see
    /// [`Self::positional_agg_dims`]). `None` from `lower_array_aggregate`
    /// (unplaceable choice) falls back to the generic expression lowering.
    fn const_array_agg(
        &mut self,
        init: &SyntaxNode,
        tm: &SyntaxNode,
        elem: usize,
        constraint: Option<&SyntaxNode>,
        env: &Rc<HashMap<String, Value>>,
        span: Span,
    ) -> Expr {
        let tn = self.text(tm).to_ascii_lowercase();
        let dir = constraint.and_then(|c| self.constraint_dirs(c).into_iter().next());
        let shape = self.const_agg_shape(init, tm, &tn, elem, constraint, span);
        let (n, lo, mdims) = (shape.n, shape.lo, shape.mdims);
        // Multi-dim positional aggregates (2-D+ table constants): rows
        // lower as sub-aggregates — the 1-D slot path Resize-truncates
        // each row to the cell width, keeping only the last cell per row.
        if let Some(dims) = mdims {
            if let Some(flat) = self.const_agg_flat_rows(init, &tn, &dims, dir == Some(false), env)
            {
                return flat;
            }
        }
        // Named/others aggregate with no textual constraint: the CHOICE
        // extent sizes and places the value (LRM 9.3.3.1). Positional
        // choices need the index subtype's left bound, which an
        // unconstrained subtype does not resolve — those keep the
        // constraint-derived paths below.
        if constraint.is_none() {
            if let Some(ex) = self.const_agg_choices(init, &tn, elem, env) {
                return ex;
            }
        }
        match n {
            Some(n) if n > 0 => self
                .lower_array_aggregate(
                    init,
                    &tn,
                    n,
                    super::expr::aggregate::AggRange {
                        lo,
                        dir_down: dir == Some(false),
                    },
                    env,
                )
                .unwrap_or_else(|| self.lower_expr(init, env)),
            _ => self.lower_expr(init, env),
        }
    }

    /// Shape of a constant array aggregate: (element count, low bound,
    /// multi-dim dims). The decl constraint gives the TRUE low bound
    /// (direction-aware; `range_low` returns the left bound, which for
    /// `downto` is the high bound — named choices would map outside the
    /// fold). Positional aggregates derive dims from their own nesting;
    /// named-choice aggregates (enum choices, `others`) are not positional
    /// — the type's resolved width gives the element count.
    fn const_agg_shape(
        &mut self,
        init: &SyntaxNode,
        tm: &SyntaxNode,
        tn: &str,
        elem: usize,
        constraint: Option<&SyntaxNode>,
        span: Span,
    ) -> super::super::expr::aggregate::ConstAggShape {
        let (n, lo) = match constraint {
            Some(c) => {
                let (lo, n) = self
                    .constraint_dims(c)
                    .into_iter()
                    .next()
                    .unwrap_or((0, self.constraint_width(c)));
                (Some(n), lo)
            }
            None => match self.positional_agg_dims(init, tn) {
                Some(dims) if !dims.is_empty() => (Some(dims[0].1), dims[0].0),
                _ => {
                    let w = self.resolve_type(tm, None, span).0;
                    self.array_agg_len(w, elem)
                }
            },
        };
        let mdims: Option<Vec<(i64, usize)>> = match constraint {
            Some(c) if !self.text(c).contains("<>") => {
                let cd = self.constraint_dims(c);
                (cd.len() >= 2).then_some(cd)
            }
            None => self.positional_agg_dims(init, tn).filter(|d| d.len() >= 2),
            _ => None,
        };
        super::super::expr::aggregate::ConstAggShape { n, lo, mdims }
    }

    /// Scalar enumeration-typed constant with a char-literal initializer:
    /// fold to the literal's declaration-order position (`constant s :
    /// vital_state_symbol_type := 'S';` — the generic lowering stores
    /// 8-bit ASCII, not the enum position). The std_logic alphabet, bit,
    /// and `character` keep the generic path, as does any other shape.
    fn const_enum_char(&mut self, init: &SyntaxNode, tm: &SyntaxNode, span: Span) -> Option<Expr> {
        let tn = self.text(tm).rsplit('.').next()?.to_ascii_lowercase();
        let Some(TypeInfo::Enum(lits)) = self.types.get(&tn) else {
            return None;
        };
        if enum_char_pos_disabled(lits) {
            return None;
        }
        let pos = enum_char_pos(lits, &self.text(init))?;
        let (w, _, _, _) = self.resolve_type(tm, None, span);
        Some(Expr::Lit(Value::from_u64(w.max(1), pos as u64)))
    }

    /// Builtin 1-D vectors (std_ulogic_vector, bit_vector, string,
    /// unsigned): named/others aggregates place elements over the decl
    /// constraint like user array types; without this the aggregate hits
    /// the generic fallback and folds to a mis-sized X (an
    /// `(OTHERS => 'U')` don't-care byte poisoned every later record field
    /// in the fold).
    fn const_vector_agg(
        &mut self,
        init: &SyntaxNode,
        tn: &str,
        constraint: Option<&SyntaxNode>,
        env: &Rc<HashMap<String, Value>>,
    ) -> Expr {
        let elem = self.array_elem_width(tn).unwrap_or(1);
        let dir = constraint.and_then(|c| self.constraint_dirs(c).into_iter().next());
        let (n, lo) = match constraint {
            Some(c) => {
                let (lo, n) = self
                    .constraint_dims(c)
                    .into_iter()
                    .next()
                    .unwrap_or((0, self.constraint_width(c)));
                (Some(n), lo)
            }
            None => (None, 0),
        };
        match n {
            Some(n) if n > 0 => self
                .lower_array_aggregate_specs(
                    init,
                    n,
                    elem,
                    None,
                    super::expr::aggregate::AggRange {
                        lo,
                        dir_down: dir == Some(false),
                    },
                    env,
                )
                .unwrap_or_else(|| self.lower_expr(init, env)),
            _ => self.lower_expr(init, env),
        }
    }

    /// Bind a successfully folded constant value: every declared name gets
    /// the value, unconstrained arrays take their shape from it, and an
    /// X-folded initializer hanging on an unbound formal generic marks the
    /// name per-instance (like a failed fold).
    fn const_bind_folded(
        &mut self,
        v: &Value,
        names: &[String],
        type_mark: Option<&SyntaxNode>,
        init: &SyntaxNode,
        d: &SyntaxNode,
    ) {
        for n in names {
            Rc::make_mut(&mut self.consts).insert(n.to_ascii_lowercase(), v.clone());
            // Unconstrained array constants take their shape from the
            // value (`C_OPTS : opts_t := (f(...), f(...));` —
            // `'length` must fold without a decl constraint).
            self.set_obj_dims_from_init(&n.to_ascii_lowercase(), type_mark, Some(init), v);
            // A constant that folded to X while its initializer hangs
            // on an unbound formal generic (X propagates through
            // arithmetic, so the fold "succeeds") is per-instance
            // just like a failed fold: record it so generate ranges
            // and other constants referencing it suppress their
            // misleading bare-context warnings.
            if !v.is_known() && self.refs_unset_generic(init) {
                self.per_instance_names.insert(n.to_ascii_lowercase());
            }
            let status = if v.is_known() { "ok" } else { "x" };
            self.dump_const(n, "constant", d.span(), status, v);
        }
    }

    /// Bind an unfoldable constant initializer as X: per-instance
    /// initializers (unbound formal generics) stay silent, impure calls
    /// keep the name bound so uses resolve, everything else warns.
    fn const_bind_unfolded(
        &mut self,
        ex: &Expr,
        names: &[String],
        init: &SyntaxNode,
        d: &SyntaxNode,
        width: usize,
    ) {
        // Keep the name bound to X (e.g. a generic with no default is
        // not constant at analysis time) so uses resolve instead of
        // cascading into unknown-identifier errors.
        // An initializer hanging (directly or through an
        // already-X-derived constant) on an unbound formal generic is
        // constant per instance (the generic map rebinds it), so the
        // bare-context fold failure is not a warning — established
        // simulators evaluate these at elaboration and stay silent.
        if self.refs_unset_generic(init) {
            // Record these constants too: expressions referencing
            // them (a generate range, another constant) inherit the
            // per-instance property. The unknown-value gate in
            // `refs_unset_generic` keeps this harmless in contexts
            // where the generic is bound.
            for n in names {
                self.per_instance_names.insert(n.to_ascii_lowercase());
            }
        } else if !self.refs_impure_call(ex) {
            self.warn(
                d.span(),
                "constant initializer is not constant; treated as X",
            );
        }
        for n in names {
            Rc::make_mut(&mut self.consts).insert(n.to_ascii_lowercase(), Value::x(width.max(1)));
            self.dump_const(n, "constant", d.span(), "unfolded", &Value::x(width.max(1)));
        }
    }
}
