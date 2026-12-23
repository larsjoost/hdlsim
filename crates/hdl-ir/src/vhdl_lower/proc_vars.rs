//! Process-local variable lowering: each variable becomes a hidden signal
//! (VHDL variables keep their value between activations, exactly like a
//! signal), and its plain-name binding is scoped to the process.

use super::*;

/// One resolved process variable's registration shape: the width and
/// type markers, the dynamic-width expression when the constraint is
/// runtime-valued, and that width's per-dim (lo, size) expressions.
struct ProcVarShape {
    width: usize,
    signed: bool,
    real: bool,
    dyn_w: Option<Expr>,
    dim_pairs: Vec<(Expr, Expr)>,
}

impl<'a> Lower<'a> {
    /// A process-local variable becomes a (hidden) signal — VHDL variables
    /// keep their value between activations, exactly like a signal. The
    /// plain-name binding is recorded in `bound` so the caller can restore
    /// it after the process body: a variable's scope is its process (LRM
    /// 1076, process declarative part), and a leaked binding would silently
    /// redirect a later process's reference to an architecture-level object
    /// of the same name into this process's private slot.
    /// The initializer follows `:=` and may be a bare name (constant or
    /// parameterless call) — see `lower_signal_decl`.
    fn init_expr_node(&self, after: &[SyntaxNode]) -> Option<SyntaxNode> {
        let e = after
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=")?;
        after[e + 1..]
            .iter()
            .find(|k| is_expr_node(k.kind()))
            .cloned()
    }

    pub(super) fn lower_process_var(
        &mut self,
        module: &mut ModuleIr,
        d: &SyntaxNode,
        proc_idx: usize,
        bound: &mut Vec<(String, Option<SigId>)>,
    ) {
        let kids = real_children(d);
        let colon = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":");
        let Some(colon) = colon else { return };
        let names: Vec<String> = kids[..colon]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k))
            .collect();
        let after = &kids[colon + 1..];
        let type_mark = after.iter().find(|k| k.kind() == SyntaxKind::Name);
        let constraint = after.iter().find(|k| k.kind() == SyntaxKind::Range);
        let init = self.init_expr_node(after);
        let span = d.span();
        let type_name = type_mark.map(|tm| self.text(tm).to_ascii_lowercase());
        let shape = self.resolve_proc_var_shape(type_mark, constraint, span);
        let init_v = init
            .as_ref()
            .and_then(|e| self.var_init_value(e, shape.width, type_mark, constraint, span));
        // The dynamic init stays an expression: re-evaluated over the folded
        // width at startup (a static const-eval at the fallback width would
        // miss, e.g. an `(others => '1')` aggregate over a runtime size).
        // An `(others => x)` replicate re-derives its count from the dynamic
        // width expression (the generic lowering baked the fallback width).
        let init_ex = match (&shape.dyn_w, init.as_ref()) {
            (Some(wexpr), Some(node)) => {
                self.dyn_proc_var_init(node, shape.width, type_mark, wexpr)
            }
            _ => None,
        };
        for n in &names {
            self.register_proc_var(
                module,
                proc_idx,
                n,
                &shape,
                init_v.clone(),
                init_ex.clone(),
                type_mark,
                constraint,
                type_name.as_ref(),
                bound,
            );
        }
    }

    /// Resolve a process variable's registration shape from its type mark
    /// and constraint: width, type markers, and the dynamic-width/dim
    /// expressions when the constraint is runtime-valued.
    fn resolve_proc_var_shape(
        &mut self,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        span: Span,
    ) -> ProcVarShape {
        // A runtime-valued array constraint (`0 TO n-1` over signals) keeps
        // the element width as the registration fallback and records the
        // bit-width expression: the simulator folds it once at startup and
        // element addressing/shape binds read the same expressions (the
        // subprogram-local fold's maps serve process slots too).
        let dyn_inits = HashMap::new();
        let (width, signed, real, dyn_w) = match type_mark {
            Some(_) => self.resolve_fn_local_width(type_mark, constraint, span, &dyn_inits),
            None => (32, false, false, None),
        };
        let dim_pairs = if dyn_w.is_some() {
            self.fn_local_dim_pairs(constraint, &dyn_inits)
        } else {
            Vec::new()
        };
        ProcVarShape {
            width,
            signed,
            real,
            dyn_w,
            dim_pairs,
        }
    }

    /// A dynamic process variable's initializer as an expression,
    /// re-evaluated over the folded width at startup.
    fn dyn_proc_var_init(
        &mut self,
        node: &SyntaxNode,
        width: usize,
        type_mark: Option<&SyntaxNode>,
        wexpr: &Expr,
    ) -> Option<Expr> {
        let saved_w = self.agg_target_w;
        let saved_str = self.str_ctx;
        // A string-typed variable's initializer lowers alphabet
        // literals as text (see `lower_fn_local_init`).
        if type_mark.is_some_and(|tm| self.string_typed(tm)) {
            self.str_ctx = true;
        }
        if node.kind() == SyntaxKind::Aggregate {
            self.agg_target_w = Some(width);
        }
        let ex = self.lower_expr(node, &self.consts.clone());
        self.str_ctx = saved_str;
        self.agg_target_w = saved_w;
        self.dyn_others_init(node, wexpr).or(Some(ex))
    }

    /// Register one process variable signal and its shape maps.
    #[allow(clippy::too_many_arguments)]
    fn register_proc_var(
        &mut self,
        module: &mut ModuleIr,
        proc_idx: usize,
        n: &str,
        shape: &ProcVarShape,
        init_v: Option<Value>,
        init_ex: Option<Expr>,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        type_name: Option<&String>,
        bound: &mut Vec<(String, Option<SigId>)>,
    ) {
        let id = module.signals.len() as SigId;
        // Key the elab real-range map by the flat signal name.
        let flat = format!(
            "{}{}{}{}",
            crate::internal_names::PROC_VAR_PREFIX,
            proc_idx,
            crate::internal_names::PROC_VAR_INFIX,
            n
        );
        module.signals.push(SignalIr {
            name: flat.clone(),
            width: shape.width,
            kind: if shape.real {
                SigKind::Real
            } else {
                SigKind::Wire
            },
            init: init_v,
            mem: None,
            signed: shape.signed,
            origin: crate::ir::SignalOrigin::ProcessVar,
            res_fn: None,
            dims: Vec::new(),
        });
        self.sig_signed.insert(id, shape.signed);
        self.sig_width.insert(id, shape.width);
        self.record_obj_shape(id, type_mark, constraint);
        self.record_var_object_shape(module, id, &flat, type_name, constraint);
        if let Some(wexpr) = &shape.dyn_w {
            self.sig_dynw.insert(id, wexpr.clone());
            if !shape.dim_pairs.is_empty() {
                self.fn_local_dims.insert(id, shape.dim_pairs.clone());
            }
            self.proc_dyn_locals
                .push((flat.clone(), wexpr.clone(), init_ex));
        }
        bound.push((n.to_string(), self.names.insert(n.to_string(), id)));
    }

    /// A process variable's `:=` initializer, const-evaled. A string-typed
    /// variable's initializer lowers alphabet literals as text — see
    /// `lower_fn_local_init`.
    fn var_init_value(
        &mut self,
        e: &SyntaxNode,
        width: usize,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        span: Span,
    ) -> Option<Value> {
        let saved_str = self.str_ctx;
        self.str_ctx = type_mark.is_some_and(|tm| self.string_typed(tm));
        let v = self.lower_const_object_init(e, width, type_mark, constraint, span);
        self.str_ctx = saved_str;
        v
    }

    /// Lower a constant object's initializer (`:= expr`) and const-eval it,
    /// with the target aggregate context armed: an `(others => x)`
    /// replicate must cover the whole object (`count = width / element
    /// width` — see `agg_target_w`; widened from string-typed targets to
    /// every aggregate for the same reason as `signal_init`). An aggregate
    /// with a type mark takes the type-driven fold (named index choices
    /// placed over the decl constraint) — the generic path replicates
    /// `others` across the whole width and drops index choices, so
    /// `(2 => '1', others => '0')` initialized all-'0'.
    fn lower_const_object_init(
        &mut self,
        e: &SyntaxNode,
        width: usize,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        span: Span,
    ) -> Option<Value> {
        let saved_w = self.agg_target_w;
        let ex = if e.kind() == SyntaxKind::Aggregate {
            self.agg_target_w = Some(width);
            match type_mark {
                Some(tm) => self.const_agg_expr(e, tm, constraint, &self.consts.clone(), span),
                None => self.lower_expr(e, &self.consts.clone()),
            }
        } else {
            self.lower_expr(e, &self.consts.clone())
        };
        self.agg_target_w = saved_w;
        self.ce(&ex)
    }

    /// An array-of-records whose every field is a 64-bit real: the flat
    /// slot is an all-f64 blob. Give it a real-marked default init
    /// (Value::slice clears the marker, and a dynamic `arr(j).field` read
    /// then decodes f64 via the 64-bit-slice-of-a-real-blob rule —
    /// without the marker it reads the raw bit pattern as an integer).
    fn mark_all_real_record_array_init(&self, module: &mut ModuleIr, id: SigId, en: &str) {
        if !self.record_all_real_fields(en) {
            return;
        }
        let sig = &mut module.signals[id as usize];
        if sig.init.is_none() {
            let mut x = Value::x(sig.width.max(1));
            x.real = true;
            sig.init = Some(x);
        }
    }

    /// Whether every field of record type `tn` is a 64-bit real.
    fn record_all_real_fields(&self, tn: &str) -> bool {
        let Some(TypeInfo::Record { fields, .. }) = self.types.get(tn) else {
            return false;
        };
        !fields.is_empty()
            && fields.iter().all(|(fn_, w, _)| {
                *w == 64
                    && self
                        .rec_field_ty
                        .get(&(tn.to_string(), fn_.clone()))
                        .is_some_and(|ft| {
                            ft == "real" || matches!(self.types.get(ft), Some(TypeInfo::Real))
                        })
            })
    }

    /// Record a process-local variable slot's type-derived maps: record
    /// element type, element-record, protected handle, and array dims.
    fn record_var_object_shape(
        &mut self,
        module: &mut ModuleIr,
        id: SigId,
        n: &str,
        type_name: Option<&String>,
        constraint: Option<&SyntaxNode>,
    ) {
        if let Some(tn) = type_name {
            if let Some(rn) = self.as_record(tn) {
                self.sig_rec.insert(id, rn.clone());
                module
                    .real_ranges
                    .insert(n.to_string(), self.record_real_ranges(&rn));
            }
            // An array-of-real variable: every element is an f64 field.
            // Element reads lower as constant slices over the flat signal,
            // so `sel_real_len` needs the per-element ranges to decode the
            // f64 pattern (the same role the record arm plays for record
            // variables; without it `real'image(arr(i))` prints the raw
            // bit pattern as an integer).
            if let Some(TypeInfo::Array {
                elem_name: Some(en),
                ..
            }) = self.types.get(tn)
            {
                if matches!(self.types.get(en), Some(TypeInfo::Real)) {
                    let w = *self.sig_width.get(&id).unwrap_or(&0) as u32;
                    let ew = 64u32;
                    let mut rr = Vec::new();
                    let mut hi = w;
                    while hi >= ew {
                        rr.push((hi - ew, hi - 1));
                        hi -= ew;
                    }
                    module.real_ranges.insert(n.to_string(), rr);
                }
            }
            if let Some(en) = self.as_elem_record_merged(tn) {
                self.sig_elem_rec.insert(id, en.clone());
                self.sig_arr_type.insert(id, tn.clone());
                self.mark_all_real_record_array_init(module, id, &en);
            }
            // Protected-type object local: member selects placeholder.
            if matches!(self.types.get(tn), Some(TypeInfo::Handle)) {
                self.sig_prot.insert(id, tn.clone());
            }
            if let Some(TypeInfo::Array { dims, .. }) = self.types.get(tn) {
                if !dims.is_empty() {
                    let dd = match constraint {
                        Some(c) => self.constraint_dims(c),
                        None => dims.clone(),
                    };
                    self.sig_dims.insert(id, dd);
                }
            }
        }
    }
}
