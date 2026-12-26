//! Subprogram lowering: function/procedure declarations and stubs, and the
//! lower_function_node body lowerer. Dynamic-width local machinery lives in
//! the `dyn_width` child.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

mod dyn_width;
mod header;
mod slot_records;
mod uplevel;

use header::SubprogramHeader;

use super::slots::{FnLocalDecls, FnSpace};
use super::*;
use crate::ir::{LocalRealRanges, RealRanges};

impl<'a> Lower<'a> {
    /// Lower an architecture-level function declaration to FuncIr. The body is
    /// lowered in slot space: slot 0 = function name (return value), then
    /// parameters, then local variables.
    pub(super) fn lower_function_decl(&mut self, module: &mut ModuleIr, f: &SyntaxNode) {
        if let Some(fi) = self.lower_function_node(f) {
            let fi = self.register_unit_func(fi);
            module.functions.push(fi);
        }
    }

    /// Whether a `SyntaxKind::Function` node (function or procedure
    /// declaration) is a true function, i.e. has a `return` before `begin`.
    /// Process-local procedures are not lowered: their bodies reference
    /// outer-scope names (ports, process aliases) that the subprogram slot
    /// space does not see.
    pub(super) fn subprogram_is_function(&self, f: &SyntaxNode) -> bool {
        for k in real_children(f) {
            if k.kind() == SyntaxKind::Ident {
                match self.kw(&k).as_str() {
                    "return" => return true,
                    "begin" => return false,
                    _ => {}
                }
            }
        }
        false
    }

    /// Name + argument count of a subprogram declaration, as a stub FuncIr —
    /// pre-registered so declarative items (constant initializers) that
    /// reference a nested subprogram before its body is lowered resolve to a
    /// call; the real body overwrites the stub afterwards.
    pub(super) fn subprogram_stub(&self, f: &SyntaxNode) -> Option<FuncIr> {
        let kids = real_children(f);
        let mut name = String::new();
        let mut seen_return = false;
        let mut seen_begin = false;
        let mut nargs = 0usize;
        for k in &kids {
            match k.kind() {
                SyntaxKind::Ident if self.kw(k) == "return" => seen_return = true,
                SyntaxKind::Ident if self.kw(k) == "begin" => seen_begin = true,
                // Operator-symbol subprogram (`FUNCTION "+" (...)`): the
                // parser wraps the quoted name in a Name node; strip the
                // quotes so uses and calls dispatch by the bare operator.
                SyntaxKind::Name if !seen_return && name.is_empty() => {
                    name = self.text(k).trim_matches('"').to_string();
                }
                SyntaxKind::PortDecl if !seen_begin => {
                    let pk = real_children(k);
                    if let Some(colon) = pk
                        .iter()
                        .position(|c| c.kind() == SyntaxKind::Punct && self.text(c) == ":")
                    {
                        nargs += pk[..colon]
                            .iter()
                            .filter(|c| c.kind() == SyntaxKind::Name)
                            .count();
                    }
                }
                _ => {}
            }
        }
        if name.is_empty() {
            return None;
        }
        Some(FuncIr {
            name,
            ret_width: 32,
            ret_ty: String::new(),
            args: (0..nargs)
                .map(|i| (format!("a{i}"), 32, String::new()))
                .collect(),
            formal_enums: Vec::new(),
            arg_real_ranges: Vec::new(),
            local_real_ranges: Vec::new(),
            defaults: Vec::new(),
            modes: vec![ArgMode::In; nargs],
            classes: vec![FormalClass::Constant; nargs],
            locals: Vec::new(),
            dyn_locals: Vec::new(),
            uplevel: Vec::new(),
            body: Stmt::Null,
            hidden: Vec::new(),
        })
    }

    /// Collect a subprogram's interface from its PortDecl declarative
    /// items: per-formal slot width/type/shapes, interface defaults, and
    /// the return width. The return mark resolves after the loop so a
    /// `return a'subtype` mark (base = an earlier formal) finds its width.
    fn lower_formal_params(
        &mut self,
        decl_nodes: &[SyntaxNode],
        ret_mark: &Option<SyntaxNode>,
        f: &SyntaxNode,
    ) -> FormalParams {
        // Params: PortDecl `a, b : integer [range] [:= default]` — names
        // before ':', type after.
        let mut fp = FormalParams {
            param_w: HashMap::new(),
            args: Vec::new(),
            arg_types: Vec::new(),
            arg_shapes: Vec::new(),
            defaults: Vec::new(),
            modes: Vec::new(),
            classes: Vec::new(),
            formal_enums: Vec::new(),
            ret_width: 32,
            ret_ty: String::new(),
        };
        for pd in decl_nodes
            .iter()
            .filter(|d| d.kind() == SyntaxKind::PortDecl)
        {
            self.push_formal(&mut fp, pd);
        }
        if let Some(tm) = ret_mark {
            fp.ret_width = match fp.param_w.get(&self.kw(tm)) {
                Some(w) => *w,
                None => self.resolve_type(tm, None, f.span()).0,
            };
            fp.ret_ty = self.kw(tm);
        }
        fp
    }

    /// Process one formal PortDecl into the accumulating `FormalParams`:
    /// width resolution (including the `b : a'subtype` base-formal
    /// adoption), the dispatch type name, interface defaults, and the
    /// per-name map pushes.
    fn push_formal(&mut self, fp: &mut FormalParams, pd: &SyntaxNode) {
        let pk = real_children(pd);
        let (names, tmark, constraint, mode, class) = self.formal_parts(pd);
        // `b : a'subtype` — the base is an earlier formal of this
        // subprogram (VHDL-2019 subprogram generics); adopt its width.
        let (w, _, _, _) = match &tmark {
            Some(tm) if fp.param_w.contains_key(&self.kw(tm)) => {
                (fp.param_w[&self.kw(tm)], false, None, false)
            }
            Some(tm) => self.resolve_type(tm, constraint.as_ref(), pd.span()),
            None => (32, false, None, false),
        };
        // The declared type name disambiguates same-width overloads at
        // dispatch (see FlatFunc::formal_types).
        let ty = tmark
            .as_ref()
            .map(|tm| self.text(tm).to_ascii_lowercase())
            .unwrap_or_default();
        let default_v = self.iface_default(&pk, w);
        let formal_enum = self.mark_is_enum(tmark.as_ref());
        for n in names {
            fp.param_w.insert(n.to_ascii_lowercase(), w);
            if let Some(tm) = &tmark {
                fp.arg_types.push((n.clone(), self.kw(tm)));
            }
            // Per-formal type mark + constraint for `record_obj_shape` —
            // the formal's element width (`string` → 8) and index
            // direction must be known while the body lowers
            // (`arg'length`, slices over locals).
            fp.arg_shapes
                .push((n.clone(), tmark.clone(), constraint.clone()));
            fp.args.push((n, w, ty.clone()));
            if formal_enum {
                fp.formal_enums.push(fp.args.len() - 1);
            }
            fp.defaults.push(default_v.clone());
            fp.modes.push(mode);
            fp.classes.push(class);
        }
    }

    /// Whether the type mark resolves to an enumeration type: the literal
    /// positions ride the frame slot as plain bits of the slot width (see
    /// `FuncIr::formal_enums`), unlike an aggregate mark whose slot the
    /// body may address field-wise.
    fn mark_is_enum(&self, tmark: Option<&SyntaxNode>) -> bool {
        let Some(tm) = tmark else {
            return false;
        };
        let tn = self
            .text(tm)
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        matches!(self.types.get(&tn), Some(TypeInfo::Enum(_)))
    }

    /// Lower a subprogram's declarative part: pre-register nested
    /// subprogram stubs (so constant initializers can reference them —
    /// `constant r : string := f;`), walk the declarative items in textual
    /// order (each may reference the ones before it — parameters, types,
    /// constants, locals; nested function declarations lower last, now
    /// that all outer slots are visible), map record-typed locals, then
    /// lower the nested subprogram bodies over their stubs. The
    /// record-map pass walks all slots and drops stale entries at every
    /// untyped slot id, so the formals mapped in `install_fn_slots` must
    /// stay typed in `fd.local_types` before this runs.
    fn lower_fn_declarative_items(
        &mut self,
        decl_nodes: &[SyntaxNode],
        nested_fns: &[SyntaxNode],
        fd: &mut FnLocalDecls,
    ) {
        for k in nested_fns {
            if let Some(stub) = self.subprogram_stub(k) {
                self.register_unit_func(stub);
            }
        }
        for d in decl_nodes {
            match d.kind() {
                SyntaxKind::PortDecl => {} // parameters were slotted above
                SyntaxKind::TypeDecl => self.lower_type_decl(d),
                SyntaxKind::SubtypeDecl => self.lower_subtype_decl(d),
                SyntaxKind::ViewDecl => self.lower_view_decl(d),
                SyntaxKind::ConstantDecl => self.lower_fn_local_constant(d, fd),
                SyntaxKind::AliasDecl => self.lower_alias_decl(d),
                SyntaxKind::AttrDecl => {
                    self.register_attr_decl(d);
                }
                SyntaxKind::FileDecl => self.lower_file_decl(d),
                SyntaxKind::VariableDecl => self.lower_fn_local_variable(d, fd),
                _ => {}
            }
        }
        // Record-typed locals (declared in the loop above): same treatment.
        self.map_slot_records(&fd.slots, &fd.local_types);
        for k in nested_fns {
            if let Some(fi) = self.lower_function_node(k) {
                self.register_unit_func(fi);
            }
        }
    }

    /// Lower a subprogram's statement part: loop variables allocated while
    /// lowering get slots after the declared ones (appended to `locals` so
    /// the runtime and const-eval slot space match), and pending
    /// constant-initializer assignments are prepended to the body (they run
    /// on every call, before any statement).
    /// The function body lowered with the string-return context installed
    /// (`RETURN "0"` is text, not a 1-bit std_logic value); the pending
    /// local-constant initializers ride into the body as leading
    /// assignments.
    fn lower_fn_body_in_ret_ctx(
        &mut self,
        ret_mark: &Option<SyntaxNode>,
        stmt_nodes: &[SyntaxNode],
        fd: &mut FnLocalDecls,
    ) -> (Stmt, Vec<(SigId, SigId)>) {
        let saved_ret_str = self.fn_ret_str;
        self.fn_ret_str = ret_mark.as_ref().is_some_and(|tm| self.string_typed(tm));
        let (body, uplevel) = self.lower_fn_body(
            stmt_nodes,
            &fd.slots,
            &mut fd.locals,
            std::mem::take(&mut fd.pending_const_inits),
        );
        self.fn_ret_str = saved_ret_str;
        (body, uplevel)
    }

    fn lower_fn_body(
        &mut self,
        stmt_nodes: &[SyntaxNode],
        slots: &[(String, usize)],
        locals: &mut Vec<SignalIr>,
        pending_const_inits: Vec<(SigId, Expr)>,
    ) -> (Stmt, Vec<(SigId, SigId)>) {
        self.extra_base = slots.len();
        self.extra_signals.clear();
        // Pre-pass the body for uplevel references (see `capture_uplevel`):
        // shadow slots for enclosing objects whose flat ids collide with
        // the frame are allocated first, so the body's statement-region
        // extras (for-loop counters) continue after them.
        let uplevel = self.capture_uplevel(stmt_nodes, slots.len());
        let body = if stmt_nodes.len() == 1 {
            self.lower_seq_stmt(&stmt_nodes[0])
        } else {
            Stmt::Block(stmt_nodes.iter().map(|k| self.lower_seq_stmt(k)).collect())
        };
        let body = if pending_const_inits.is_empty() {
            body
        } else {
            let mut ss: Vec<Stmt> = pending_const_inits
                .into_iter()
                .map(|(id, e)| Stmt::Assign {
                    lhs: Expr::Sig(id),
                    rhs: e,
                    nba: false,
                })
                .collect();
            ss.push(body);
            Stmt::Block(ss)
        };
        for sig in self.extra_signals.drain(..) {
            locals.push(sig);
        }
        self.extra_base = 0;
        (body, uplevel)
    }

    /// Width for an unconstrained vector/string return type mark (`return
    /// bit_vector` / `return string`): the widest returned expression. The
    /// declared width (fallback 32) seeds the max.
    fn unconstrained_ret_width(
        &mut self,
        ret_mark: &Option<SyntaxNode>,
        body: &Stmt,
        ret_width: usize,
        span: Option<Span>,
    ) -> usize {
        let is_uncon = ret_mark
            .as_ref()
            .map(|tm| self.kw(tm))
            .and_then(|tn| self.types.get(&tn))
            .is_some_and(|ti| matches!(ti, TypeInfo::Vector { .. } | TypeInfo::Array { .. }));
        if !is_uncon {
            return ret_width;
        }
        let mut rets = Vec::new();
        collect_return_exprs(body, &mut rets);
        let mut w = ret_width;
        for r in &rets {
            w = w.max(self.est_width_warn(r, span));
        }
        w
    }

    pub(super) fn lower_function_node(&mut self, f: &SyntaxNode) -> Option<FuncIr> {
        let hdr = self.split_subprogram_header(f)?;
        let SubprogramHeader {
            name,
            ret_mark,
            decl_nodes,
            nested_fns,
            stmt_nodes,
        } = hdr;
        // Registered before the body lowers (see `note_impure_marker`).
        self.note_impure_marker(f, &name);
        let fp = self.lower_formal_params(&decl_nodes, &ret_mark, f);
        Some(self.lower_fn_into_slots(name, &ret_mark, fp, &decl_nodes, &nested_fns, &stmt_nodes))
    }

    /// Lower a subprogram's body in its slot space (see
    /// [`Lower::install_fn_slots`]): install the slots, lower the
    /// declarative items and statements, fold the unconstrained-return
    /// width while the function's own slot mappings are still installed,
    /// then restore the enclosing scope. The hidden shape slots ride at the
    /// front of `FuncIr.locals` so the flat slot list keeps one entry per
    /// SigId.
    fn lower_fn_into_slots(
        &mut self,
        name: String,
        ret_mark: &Option<SyntaxNode>,
        fp: FormalParams,
        decl_nodes: &[SyntaxNode],
        nested_fns: &[SyntaxNode],
        stmt_nodes: &[SyntaxNode],
    ) -> FuncIr {
        let FormalParams {
            args,
            arg_types,
            arg_shapes,
            defaults,
            modes,
            classes,
            formal_enums,
            ret_width,
            ret_ty,
            ..
        } = fp;
        let FnSpace {
            slots,
            hidden_sigs,
            hidden,
            guard,
        } = self.install_fn_slots(&name, ret_width, &args, &arg_types, &arg_shapes);
        // Formals/locals now in `names`: outer constants of the same name in
        // the lowering env must not shadow them (see `fn_scope`).
        self.fn_scope += 1;
        // Function-local constants whose initializer is not const-evalable at
        // lower time (e.g. `constant msb := min(arg'length, size) - 1;` in
        // std_logic_arith): they get a runtime slot and the initializer is
        // evaluated on every call, prepended to the body as an assignment.
        // Locals whose constraint depends on subprogram formals — const-eval
        // re-folds their widths per call (see `FuncIr.dyn_locals`).
        let mut fd = FnLocalDecls::new(slots, hidden_sigs);
        fd.local_types.extend(arg_types.iter().cloned());
        self.lower_fn_declarative_items(decl_nodes, nested_fns, &mut fd);
        let (body, uplevel) = self.lower_fn_body_in_ret_ctx(ret_mark, stmt_nodes, &mut fd);
        self.names = self.names_stack.pop().unwrap_or_default();
        self.fn_scope -= 1;
        let wspan = ret_mark
            .as_ref()
            .map(|n| n.span())
            .or_else(|| stmt_nodes.first().map(|n| n.span()));
        let ret_width = self.unconstrained_ret_width(ret_mark, &body, ret_width, wspan);
        // Reset the slot-id record mappings to their entry state (see
        // `FnSlotScope`): this runs after the return-width fixup above,
        // which still reads the function's own slot mappings.
        guard.restore(self);
        // Per-formal real-field ranges while the type registry is still
        // installed (slots carry no type metadata at runtime).
        let (arg_real_ranges, local_real_ranges) =
            self.subprogram_real_ranges(&args, &fd, &ret_ty, ret_width);
        FuncIr {
            name,
            ret_width: ret_width.max(1),
            ret_ty,
            args,
            formal_enums,
            arg_real_ranges,
            local_real_ranges,
            defaults,
            modes,
            classes,
            locals: fd.locals,
            dyn_locals: fd.dyn_locals,
            uplevel,
            body,
            hidden,
        }
    }

    /// Per-formal and per-local real-field ranges while the type registry
    /// is still installed (slots carry no type metadata at runtime): a
    /// `real` formal's slot carries the IEEE-754 marker, a record with
    /// real fields its per-field word spans, and a real return type's
    /// slot 0 the matching span (registered on the local side, slot 0).
    fn subprogram_real_ranges(
        &self,
        args: &[(String, usize, String)],
        fd: &FnLocalDecls,
        ret_ty: &str,
        ret_width: usize,
    ) -> (RealRanges, LocalRealRanges) {
        let arg_real_ranges = self.formals_real_ranges(args);
        let mut local_real_ranges = fd.local_real_ranges.clone();
        if let Some(rr) = self.ret_slot_real_ranges(ret_ty, ret_width) {
            local_real_ranges.insert(0, rr);
        }
        (arg_real_ranges, local_real_ranges)
    }

    /// Real-field bit ranges of a formal's declared type mark: record
    /// types recurse (first field = MSB), every other type has none.
    pub(in crate::vhdl_lower) fn formal_real_ranges(
        &self,
        tn: &str,
        width: usize,
    ) -> Vec<(u32, u32)> {
        if let Some(rn) = self.as_record(tn) {
            return self.record_real_ranges(&rn);
        }
        // An array-of-real formal: f64 element words, `(hi-64, hi-1)` per
        // element, same shape the return slot registers — element reads
        // `v(i)` resolve through these and decode f64 instead of raw bits.
        if self.ret_is_real_array(tn) {
            let mut rr = Vec::new();
            let mut hi = width.max(64) as u32;
            while hi >= 64 {
                rr.push((hi - 64, hi - 1));
                hi -= 64;
            }
            return rr;
        }
        Vec::new()
    }

    /// `formal_real_ranges` over every formal of a subprogram, in order.
    fn formals_real_ranges(&self, args: &[(String, usize, String)]) -> Vec<Vec<(u32, u32)>> {
        args.iter()
            .map(|(_, w, tn)| self.formal_real_ranges(tn, *w))
            .collect()
    }

    /// Real-field ranges for slot 0 (the return value) when the return
    /// type is an array whose elements are entirely f64 words: an array
    /// of real, or an array of a record whose every field is real (the
    /// record's f64 words replicate per element). Registering them marks
    /// the ret value real at runtime, so element and field reads over
    /// the call result (`F(a)(i)`, `F(a)(i).field`) decode f64 instead
    /// of raw bit patterns. A mixed record must not register: the
    /// whole-value real mark would mislabel its non-real fields.
    fn ret_slot_real_ranges(
        &self,
        ret_ty: &str,
        ret_width: usize,
    ) -> Option<(u32, Vec<(u32, u32)>)> {
        let TypeInfo::Array {
            elem,
            elem_name: Some(en),
            ..
        } = self.types.get(ret_ty)?
        else {
            return None;
        };
        let ew = (*elem).max(1) as u32;
        let is_real_elem = matches!(self.types.get(en), Some(TypeInfo::Real));
        let rec = self.as_record(en).filter(|rn| self.record_all_real(rn));
        if !is_real_elem && rec.is_none() {
            return None;
        }
        // The element's f64 words: one whole element for `real`, else the
        // record's own real-field ranges.
        let per_elem: Vec<(u32, u32)> = if is_real_elem {
            vec![(0, ew - 1)]
        } else {
            let rn = rec.unwrap_or_default();
            self.record_real_ranges(&rn)
        };
        let count = (ret_width.max(ew as usize) / ew as usize).max(1) as u32;
        let mut rr = Vec::new();
        for k in 0..count {
            let hi = (k + 1) * ew;
            for (l, h) in &per_elem {
                rr.push((hi - ew + l, hi - ew + h));
            }
        }
        Some((0, rr))
    }

    /// Whether a type mark is an array whose element type is `real`
    /// (`type REAL_ARR_3 is array (0 to 2) of real`) — its values carry
    /// f64 element words.
    fn ret_is_real_array(&self, tn: &str) -> bool {
        match self.types.get(tn) {
            Some(TypeInfo::Array {
                elem_name: Some(en),
                ..
            }) => matches!(self.types.get(en), Some(TypeInfo::Real)),
            _ => false,
        }
    }
}

/// A subprogram's interface, collected from its PortDecl declarative items.
struct FormalParams {
    /// name → lowered width, so a `b : a'subtype` formal adopts its base
    param_w: HashMap<String, usize>,
    /// (name, width, declared type name) — the dispatch key set
    args: Vec<(String, usize, String)>,
    /// (name, type mark) for record/elem-record/protected mapping
    arg_types: Vec<(String, String)>,
    /// (name, type mark, constraint) for `record_obj_shape`
    arg_shapes: Vec<(String, Option<SyntaxNode>, Option<SyntaxNode>)>,
    /// per-formal interface default, const-evaled
    defaults: Vec<Option<Value>>,
    /// per-formal mode (LRM 1076 §4.3) — `in` unless declared otherwise
    modes: Vec<ArgMode>,
    /// per-formal object class (LRM 1076 §4.3) — the `signal`/`variable`/
    /// `constant` keyword before the colon; `constant`/`variable` default
    /// by mode when unmarked
    classes: Vec<FormalClass>,
    /// Indices into `args` of enum-typed formals (see `FuncIr::formal_enums`)
    formal_enums: Vec<usize>,
    /// return width, resolved after the formal loop
    ret_width: usize,
    /// return type mark (lowercased), empty when the subprogram has none
    ret_ty: String,
}
