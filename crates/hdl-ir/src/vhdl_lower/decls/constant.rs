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
struct ConstDeclParse {
    names: Vec<String>,
    type_mark: Option<SyntaxNode>,
    constraint: Option<SyntaxNode>,
    init: Option<SyntaxNode>,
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
        let want_str = type_mark.is_some_and(|tm| self.string_typed(tm));
        let saved_str = self.str_ctx;
        self.str_ctx = want_str;
        let ex = match type_mark {
            Some(tm)
                if init.kind() == SyntaxKind::CharLiteral || {
                    let t = self.text(&init);
                    t.len() == 3 && t.starts_with('\'') && t.ends_with('\'')
                } =>
            {
                self.const_enum_char(&init, tm, d.span())
                    .unwrap_or_else(|| self.lower_expr(&init, &env))
            }
            Some(tm) if init.kind() == SyntaxKind::Aggregate => {
                self.const_agg_expr(&init, tm, p.constraint.as_ref(), &env, d.span())
            }
            _ => self.lower_expr(&init, &env),
        };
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

    /// Defer-to-runtime binding of an unfoldable constant whose
    /// initializer contains a design-function call (LRM 1076 §4.3.2 —
    /// elaboration evaluates it): a plain-named module signal (the
    /// runtime slot, registered like a signal declaration) plus a t=0
    /// assignment the kernel evaluates at simulation start. Uses resolve
    /// through the signal namespace, so element/field reads behave like
    /// any array/record object. Returns false — keeping the X binding —
    /// when the initializer holds no callable body.
    fn const_bind_runtime(
        &mut self,
        module: &mut ModuleIr,
        ex: &Expr,
        p: &ConstDeclParse,
        d: &SyntaxNode,
    ) -> bool {
        if !self.refs_design_call(ex) {
            return false;
        }
        // A call chain the kernel would misexecute — suspension bodies
        // (wait inside an inline-run body: the constant would change value
        // mid-simulation), recursion (the depth guard truncates to a
        // silent wrong value) or a failing report/assert (the initializer
        // would fail elaboration; the runtime slot would merely replay the
        // failure at t=0) — cannot back a runtime slot: keep the X
        // binding, and the W0401 warning for pure calls.
        if self.refs_misexecuted_calls(ex) {
            return false;
        }
        // An initializer hanging on an unbound formal generic is constant
        // per instance: the bare module has no value to slot, and the
        // bare-context fold failure must stay silent (const_bind_unfolded
        // records the per-instance property).
        if p.init
            .as_ref()
            .is_some_and(|init| self.refs_unset_generic(init))
        {
            return false;
        }
        let span = d.span();
        for n in &p.names {
            // All-or-nothing: a taken name keeps the whole declaration on
            // the X path (a partial binding would split its uses).
            if self.names.contains_key(n) || self.names.keys().any(|k| k.eq_ignore_ascii_case(n)) {
                return false;
            }
        }
        for n in &p.names {
            match self.register_runtime_const_slot(
                module,
                n,
                p.type_mark.as_ref(),
                p.constraint.as_ref(),
                span,
            ) {
                Some(id) => {
                    self.pending_runtime_const_inits.push((id, ex.clone()));
                    // The dump is the elaboration-time view: the slot's real
                    // width is known even though its value is not, so the
                    // placeholder carries the slot width, not 1.
                    let w = module.signals[id as usize].width.max(1);
                    self.dump_const(n, "constant", d.span(), "runtime", &Value::x(w));
                }
                // Unreachable after the taken-name pre-check above (same
                // test); bailing keeps the X binding for any remainder.
                None => return false,
            }
        }
        true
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
    fn const_agg_expr(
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
                let fields = self.record_fields_of_type(&tn);
                if fields.is_empty() {
                    self.lower_expr(init, env)
                } else {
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
        let (n, lo) = match constraint {
            Some(c) => {
                let n = self.constraint_width(c);
                let lo = self.range_low(c, env).unwrap_or(0);
                (Some(n), lo)
            }
            None => match self.positional_agg_dims(init, &tn) {
                Some(dims) if !dims.is_empty() => (Some(dims[0].1), dims[0].0),
                // Named-choice aggregates (enum choices, `others`) are not
                // positional — the type's resolved width gives the element
                // count, as before.
                _ => {
                    let w = self.resolve_type(tm, None, span).0;
                    self.array_agg_len(w, elem)
                }
            },
        };
        // Multi-dim positional aggregates (2-D+ table constants): rows
        // lower as sub-aggregates — the 1-D slot path Resize-truncates
        // each row to the cell width, keeping only the last cell per row.
        let mdims: Option<Vec<(i64, usize)>> = match constraint {
            Some(c) if !self.text(c).contains("<>") => {
                let cd = self.constraint_dims(c);
                (cd.len() >= 2).then_some(cd)
            }
            None => self.positional_agg_dims(init, &tn).filter(|d| d.len() >= 2),
            _ => None,
        };
        if let Some(dims) = mdims {
            if let Some(flat) = self.const_agg_flat_rows(init, &tn, &dims, env) {
                return flat;
            }
        }
        match n {
            Some(n) if n > 0 => self
                .lower_array_aggregate(init, &tn, n, lo, env)
                .unwrap_or_else(|| self.lower_expr(init, env)),
            _ => self.lower_expr(init, env),
        }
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
        let (n, lo) = match constraint {
            Some(c) => (
                Some(self.constraint_width(c)),
                self.range_low(c, env).unwrap_or(0),
            ),
            None => (None, 0),
        };
        match n {
            Some(n) if n > 0 => self
                .lower_array_aggregate_specs(init, n, lo, elem, None, env)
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

use crate::vhdl_lower::slots::FnLocalDecls;

/// Resolved type shape of a function-local constant (for the runtime-slot
/// fallback SignalIr).
struct FnLocalShape {
    width: usize,
    signed: bool,
    real: bool,
}

/// Parsed header of a function-local constant declaration: the declared
/// names, the type mark, the constraint (whole-tail `find` form — kept
/// distinct from the type-part-only scan in `parse_const_decl`), and the
/// initializer (see `parse_const_decl` for the `:=` handling).
struct FnConstParse {
    names: Vec<String>,
    type_mark: Option<SyntaxNode>,
    constraint: Option<SyntaxNode>,
    init: Option<SyntaxNode>,
}

impl<'a> Lower<'a> {
    /// Function-local constant declaration. If the initializer is
    /// const-evalable it is bound in `consts` like a package-level constant.
    /// Otherwise (e.g. `constant msb := min(arg'length, size) - 1;` in
    /// std_logic_arith — valid VHDL, ModelSim accepts it) the constant gets a
    /// runtime slot and the initializer is evaluated on every call: the
    /// lowered initializer is handed back in `pending` so the caller can
    /// prepend `slot := init;` assignments to the function body. No warning:
    /// the value is legitimately dynamic, not a degraded construct.
    pub(in crate::vhdl_lower) fn lower_fn_local_constant(
        &mut self,
        d: &SyntaxNode,
        fd: &mut FnLocalDecls,
    ) {
        let Some(p) = self.parse_fn_const_decl(d) else {
            return;
        };
        let env = self.consts.clone();
        let type_mark = p.type_mark.as_ref();
        let constraint = p.constraint.as_ref();
        let (width, signed, _, real) = type_mark
            .map(|tm| self.resolve_type(tm, constraint, d.span()))
            .unwrap_or((32, false, None, false));
        let shape = FnLocalShape {
            width,
            signed,
            real,
        };
        if let Some(tm) = type_mark {
            let tn = self.text(tm).to_ascii_lowercase();
            for n in &p.names {
                self.const_types.insert(n.to_ascii_lowercase(), tn.clone());
                fd.local_types.push((n.clone(), self.kw(tm)));
            }
        }
        // Inline array constraint: record the object's shape (dims +
        // directions) the same way declaration-level constants do, so
        // index/slice addressing of a local constant remaps too.
        self.record_const_shapes(type_mark, constraint, &p.names);
        let Some(init) = p.init else {
            for n in &p.names {
                Rc::make_mut(&mut self.consts)
                    .insert(n.to_ascii_lowercase(), Value::x(width.max(1)));
            }
            return;
        };
        let saved_str = self.str_ctx;
        self.str_ctx = type_mark.is_some_and(|tm| self.string_typed(tm));
        let ex = match type_mark {
            Some(tm) if init.kind() == SyntaxKind::Aggregate => {
                self.const_agg_expr(&init, tm, constraint, &env, d.span())
            }
            _ => self.lower_expr(&init, &env),
        };
        self.str_ctx = saved_str;
        match self.ce_env(&ex, &env) {
            Some(v) => self.fn_local_bind_folded(&v, &p.names, d),
            None => self.fn_local_bind_dynamic(&ex, &p.names, d, shape, fd),
        }
    }

    /// Parse a function-local constant declaration header (see
    /// [`FnConstParse`]).
    fn parse_fn_const_decl(&self, d: &SyntaxNode) -> Option<FnConstParse> {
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
        let constraint = kids[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Range)
            .cloned();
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
        Some(FnConstParse {
            names,
            type_mark,
            constraint,
            init,
        })
    }

    /// Bind a const-evalable function-local constant (like a package-level
    /// one, tagged "local" in the dump).
    fn fn_local_bind_folded(&mut self, v: &Value, names: &[String], d: &SyntaxNode) {
        for n in names {
            Rc::make_mut(&mut self.consts).insert(n.to_ascii_lowercase(), v.clone());
            let status = if v.is_known() { "ok" } else { "x" };
            self.dump_const(n, "local", d.span(), status, v);
        }
    }

    /// Bind a dynamic function-local constant: a runtime slot per name, the
    /// initializer re-evaluated on every call via the pending
    /// `slot := init` assignments.
    fn fn_local_bind_dynamic(
        &mut self,
        ex: &Expr,
        names: &[String],
        d: &SyntaxNode,
        shape: FnLocalShape,
        fd: &mut FnLocalDecls,
    ) {
        for n in names {
            let id = fd.slots.len() as SigId;
            fd.slots.push((n.clone(), shape.width.max(1)));
            self.names.insert(n.clone(), id);
            fd.locals.push(SignalIr {
                name: n.clone(),
                width: shape.width.max(1),
                kind: if shape.real {
                    SigKind::Real
                } else {
                    SigKind::Wire
                },
                init: None,
                mem: None,
                signed: shape.signed,
            });
            // Not bound in `consts`: expression uses resolve through
            // `names` to the runtime slot (consts are checked first in
            // lower_expr's env), and const contexts fall back to the
            // default width silently — the real value is computed per
            // call.
            fd.pending_const_inits.push((id, ex.clone()));
            fd.dyn_const_inits.insert(id, ex.clone());
            self.dump_const(
                n,
                "local",
                d.span(),
                "dynamic",
                &Value::x(shape.width.max(1)),
            );
        }
    }
}
