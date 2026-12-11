//! VHDL operator lowering: infix `BinExpr` (concatenation `&` and the
//! binary operators, with signed-compare marking) and prefix `UnaryExpr`
//! (with the `-literal` signed fold). Split out of `expr.rs` to keep every
//! function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    pub(super) fn lower_bin_expr(&mut self, e: &SyntaxNode, env: &HashMap<String, Value>) -> Expr {
        let kids = real_children(e);
        let exprs: Vec<&SyntaxNode> = kids.iter().filter(|k| is_expr_node(k.kind())).collect();
        let op_text: String = kids
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Punct || k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .collect::<Vec<_>>()
            .join("");
        if op_text == "&" && exprs.len() == 2 {
            // Concatenation.
            return Expr::Concat(vec![
                self.lower_expr(exprs[0], env),
                self.lower_expr(exprs[1], env),
            ]);
        }
        let Some(op) = vhdl_binop(&op_text) else {
            self.err(e.span(), format!("unsupported operator '{}'", op_text));
            return Expr::Lit(Value::x(1));
        };
        if exprs.len() == 2 {
            let le = self.lower_expr(exprs[0], env);
            let re = self.lower_expr(exprs[1], env);
            // A user-defined operator overload on record-typed operands
            // must run as a call: the kernel's flat BinOp would add the
            // packed record fields as one integer, which has no VHDL
            // meaning (and X data fields poison every bit — see the
            // decimal_t `+`/`*` pipeline case).
            if let Some(cname) = self.record_op_call_name(&op_text, exprs[0], exprs[1]) {
                let nodes: Vec<SyntaxNode> = exprs.iter().map(|n| (*n).clone()).collect();
                let shapes = self.call_shape_binds(&cname, &[le.clone(), re.clone()], &nodes);
                return Expr::Call {
                    name: cname,
                    args: vec![le, re],
                    shapes,
                };
            }
            self.mark_signed_compare(op, le, re)
        } else {
            Expr::Lit(Value::x(1))
        }
    }

    /// Operand node with enclosing parentheses stripped: `abs(x)` parses
    /// the operand as a ParenExpr, and the operand-type helpers below are
    /// name/shape-based, so the wrapper must come off before resolving
    /// (otherwise `abs(rec)` misses the record overload and lowers as a
    /// bitwise builtin over packed record bits).
    fn unparen_operand(&self, n: &SyntaxNode) -> SyntaxNode {
        let mut cur = n.clone();
        while cur.kind() == SyntaxKind::ParenExpr {
            match real_children(&cur)
                .into_iter()
                .find(|k| is_expr_node(k.kind()))
            {
                Some(inner) => cur = inner,
                None => break,
            }
        }
        cur
    }

    /// Name for the call a record-typed unary operator lowers to: the
    /// bare operator name, a specialization of the unique visible
    /// one-argument overload that takes the operand's record type, or
    /// None to keep the predefined unary op.
    ///
    /// Mirrors `record_op_call_name` for the unary form (`-x`, `abs x`):
    /// the kernel's flat Un negates/inverts the operand's packed bits,
    /// which has no VHDL meaning on a record. The operand's type comes
    /// from `operand_record_type` (bare/indexed names) or, for a
    /// selected name `obj.field`, from the FIELD's own type mark — an
    /// overload taking the field's record type must dispatch (e.g. `-`
    /// on a complex's record-typed `im` field).
    /// Mirrors `record_op_call_name` for the unary form (`-x`, `abs x`,
    /// and the operator-designator call `"abs"(x)`): the kernel's flat Un
    /// negates/inverts the operand's packed bits, which has no VHDL
    /// meaning on a record. The operand's type comes from
    /// `operand_record_type` (bare/indexed names) or, for a selected
    /// name `obj.field`, from the FIELD's own type mark — an overload
    /// taking the field's record type must dispatch (e.g. `-` on a
    /// complex's record-typed `im` field).
    pub(super) fn record_unary_op_call_name(&mut self, op: &str, n: &SyntaxNode) -> Option<String> {
        let fname = op.to_ascii_lowercase();
        if !self.has_visible_fn(&fname) && !self.funcs_ce.contains_key(&fname) {
            return None;
        }
        let n = self.unparen_operand(n);
        let ot = self
            .operand_record_type(&n)
            .or_else(|| self.selected_field_record_type(&n));
        let Some(ot) = ot else {
            // The operand is a call whose same-name overloads return
            // several marks. The runtime executes one of them (its own
            // dispatch); the operand's type is whichever mark a bodied
            // unary taker of this operator accepts. Exactly one
            // qualifying mark pins the specialization — without it the
            // runtime dispatch is a same-width record roulette (a
            // 128-bit complex read as a 128-bit float_t) or the
            // predefined op mangles packed record bits.
            if let Some(ot) = self.ambiguous_call_operand_mark(&n, &fname) {
                let takers = self.bodied_type_takers(&fname, Some(&ot), None);
                let takers: Vec<FuncIr> =
                    takers.into_iter().filter(|f| f.args.len() == 1).collect();
                if let [one] = takers.as_slice() {
                    return Some(self.register_op_specialization(&fname, one, &ot, ""));
                }
            }
            return None;
        };
        let takers = self.bodied_type_takers(&fname, Some(&ot), None);
        // Unary overloads only: a two-argument overload of the same name
        // (e.g. a binary `-`) must not match a one-operand use.
        let takers: Vec<FuncIr> = takers.into_iter().filter(|f| f.args.len() == 1).collect();
        match takers.as_slice() {
            [one] => Some(self.register_op_specialization(&fname, one, &ot, "")),
            [] => None,
            _ => Some(fname),
        }
    }

    /// Record type of a selected name `obj.field`: the FIELD's type mark
    /// via the base object's record type. `operand_record_type`
    /// deliberately refuses dotted names (a scalar field must not reach
    /// the base record's overload); this resolves the field's own type,
    /// which may itself be a record. Anything else returns None.
    fn selected_field_record_type(&self, n: &SyntaxNode) -> Option<String> {
        let t = self.text(n).to_ascii_lowercase();
        let (base, field) = t.rsplit_once('.')?;
        let id = self.sig_id(base)?;
        let rec = self.sig_rec.get(&id)?.clone();
        self.rec_field_ty.get(&(rec, field.to_string())).cloned()
    }

    /// Whether an infix operator must lower to a call of the user's
    /// overload: a visible function carries the operator's name
    /// (`FUNCTION "+" (...)`) and at least one operand resolves to a
    /// record type by name. Scalar and vector operands keep the raw
    /// BinOp: their binop is the predefined one, and the width model
    /// cannot always separate same-width overloads.
    /// Name for the call a record-typed infix operator lowers to: the
    /// bare operator name, a specialization of the unique visible
    /// overload that takes the operands' record types, or None to keep
    /// the predefined binop.
    ///
    /// The runtime pool has no type registry: widths alias (an
    /// unconstrained `complex_array_t` formal and a `complex` element
    /// are both w128), so a wrong-type pick recurses forever (`z1 * z2`
    /// landing in the array overload's element multiply, which
    /// multiplies elements again). When the lowerer knows both operand
    /// types and exactly one distinct bodied overload takes them, it
    /// emits the call to a specialization — a one-candidate clone of
    /// that overload registered under `op#ltype,rtype` — so dispatch
    /// cannot land on a differently-typed same-width overload (LRM 1076
    /// §4.3.3 resolves overloads by parameter type mark before any
    /// width tie-break). With several type-matching overloads the bare
    /// name keeps runtime width arbitration; with none the predefined
    /// binop stands.
    pub(super) fn record_op_call_name(
        &mut self,
        op: &str,
        ln: &SyntaxNode,
        rn: &SyntaxNode,
    ) -> Option<String> {
        let fname = op.to_ascii_lowercase();
        if !self.has_visible_fn(&fname) && !self.funcs_ce.contains_key(&fname) {
            return None;
        }
        let ln = self.unparen_operand(ln);
        let rn = self.unparen_operand(rn);
        let lt = self.operand_record_type(&ln);
        let rt = self.operand_record_type(&rn);
        if lt.is_none() && rt.is_none() {
            // Both operands may be call results whose return marks are
            // record types (the infix sibling of ambiguous_call_operand_mark):
            // resolve each call operand's qualifying record mark and try again.
            let lt2 = self.ambiguous_call_operand_mark_bin(&ln, &fname);
            let rt2 = self.ambiguous_call_operand_mark_bin(&rn, &fname);
            if lt2.is_none() && rt2.is_none() {
                return None;
            }
            let takers = self.bodied_type_takers(&fname, lt2.as_deref(), rt2.as_deref());
            return match takers.as_slice() {
                [one] if lt2.is_some() && rt2.is_some() => Some(self.register_op_specialization(
                    &fname,
                    one,
                    lt2.as_deref().unwrap_or_default(),
                    rt2.as_deref().unwrap_or_default(),
                )),
                [] => self.stub_fallback(&fname, lt2.as_deref(), rt2.as_deref()),
                _ => Some(fname),
            };
        }
        let takers = self.bodied_type_takers(&fname, lt.as_deref(), rt.as_deref());
        match takers.as_slice() {
            [one] if lt.is_some() && rt.is_some() => Some(self.register_op_specialization(
                &fname,
                one,
                lt.as_deref().unwrap_or_default(),
                rt.as_deref().unwrap_or_default(),
            )),
            [] => self.stub_fallback(&fname, lt.as_deref(), rt.as_deref()),
            _ => Some(fname),
        }
    }

    /// No bodied overload is visible yet, but a spec-declared bodiless
    /// stub with matching formal type marks proves a user overload exists
    /// (a package body lowers its subprograms in order, so a function
    /// declared before the operator's body only sees the spec stub). Emit
    /// the bare operator call — runtime dispatch sees every registered
    /// body — instead of a native BinOp over packed record bits.
    fn stub_fallback(&self, fname: &str, lt: Option<&str>, rt: Option<&str>) -> Option<String> {
        let takes = |f: &FuncIr, pos: usize, ty: Option<&str>| match ty {
            None => true,
            Some(t) => f.args.get(pos).is_some_and(|a| !a.2.is_empty() && a.2 == t),
        };
        let mut cands: Vec<&FuncIr> = Vec::new();
        if let Some((_, c)) = self.func_cands(fname) {
            cands.extend(c.iter());
        }
        if let Some(c) = self.funcs_ce.get(fname) {
            cands.extend(c.iter().map(|f| &**f));
        }
        let found = cands
            .iter()
            .any(|f| crate::ir::is_bodiless(&f.body) && takes(f, 0, lt) && takes(f, 1, rt));
        found.then(|| fname.to_string())
    }

    /// Visible bodied overloads whose declared formal type marks accept
    /// the operands' record types positionally (`FuncIr.args[j].2`; an
    /// unknown operand type on one side is accepted by any bodied
    /// formal). Both tables count: package overloads reach a use site
    /// through the design-wide `funcs_ce` mirror, while the unit's own
    /// functions are in `funcs` — the same overload registered in both
    /// is one taker (deduplicated by signature). A bodiless declaration
    /// (the ieee packages ship spec-only here) never counts: the
    /// runtime prefers bodied candidates, so a bodiless taker would
    /// green-light a dispatch the runtime then answers with a
    /// wrong-type bodied overload.
    fn bodied_type_takers(&self, fname: &str, lt: Option<&str>, rt: Option<&str>) -> Vec<FuncIr> {
        let takes = |f: &FuncIr, pos: usize, ty: Option<&str>| match ty {
            None => true,
            Some(t) => f.args.get(pos).is_some_and(|a| !a.2.is_empty() && a.2 == t),
        };
        let sig = |f: &FuncIr| {
            (
                f.name.to_ascii_lowercase(),
                f.args
                    .iter()
                    .map(|a| (a.1, a.2.clone()))
                    .collect::<Vec<_>>(),
            )
        };
        let mut cands: Vec<&FuncIr> = Vec::new();
        if let Some((_, c)) = self.func_cands(fname) {
            cands.extend(c.iter());
        }
        if let Some(c) = self.funcs_ce.get(fname) {
            cands.extend(c.iter().map(|f| &**f));
        }
        let mut takers: Vec<FuncIr> = Vec::new();
        let mut seen: Vec<(String, Vec<(usize, String)>)> = Vec::new();
        for f in cands {
            if crate::ir::is_bodiless(&f.body) || seen.contains(&sig(f)) {
                continue;
            }
            if takes(f, 0, lt) && takes(f, 1, rt) {
                seen.push(sig(f));
                takers.push(f.clone());
            }
        }
        takers
    }

    /// Register the one-candidate specialization `op#ltype,rtype` for a
    /// unique type-matching overload: a clone in the unit's function
    /// list (the runtime pool), the lowerer's dispatch table, and the
    /// shared const-eval table (specialized on write — it is an `Rc`
    /// cloned into every unit lowerer). Idempotent per operand-type
    /// pair, so many call sites share one registration.
    fn register_op_specialization(
        &mut self,
        fname: &str,
        taker: &FuncIr,
        lt: &str,
        rt: &str,
    ) -> String {
        let mangled = format!("{}#{},{}", fname, lt, rt);
        if self.funcs.contains_key(&mangled) {
            return mangled;
        }
        let mut spec = taker.clone();
        spec.name = mangled.clone();
        self.pending_funcs.push(spec.clone());
        self.funcs.entry(mangled.clone()).or_default().push(spec);
        let mut ce_spec = taker.clone();
        ce_spec.name = mangled.clone();
        std::rc::Rc::make_mut(&mut self.funcs_ce)
            .entry(mangled.clone())
            .or_default()
            .push(std::rc::Rc::new(ce_spec));
        self.invalidate_suspends_for(&mangled);
        mangled
    }

    /// Record type of an operator operand: a bare or indexed name of a
    /// record-valued object, or a record-returning function call. The
    /// node kind picks the view:
    /// - bare `sig` — the object's own type (a record's type mark, or the
    ///   ARRAY type mark for an array of records: the element type would
    ///   hijack `a * b` to the element overload, whose body's element
    ///   multiply then recurses);
    /// - indexed `a(i)` (a `Call` node) — one ELEMENT: the element record
    ///   (`sig_elem_rec`), the type the element overload takes;
    /// - slice `a(0 to 1)` (a `PartSelect`) — still the array type mark;
    /// - a call over a non-object base — the callee's record return type
    ///   (`call_record_return_type`).
    ///
    /// Anything else returns None: a selected name `sig.field` is the
    /// FIELD's type, not the base object's (the field may be real/scalar
    /// — treating it as the record would dispatch field arithmetic to the
    /// record overload and recurse). Mis-detecting an operand would
    /// hijack predefined binops.
    fn operand_record_type(&self, n: &SyntaxNode) -> Option<String> {
        let indexed = n.kind() == SyntaxKind::Call;
        let sliced = n.kind() == SyntaxKind::PartSelect;
        // A qualified aggregate `complex'(1.5, -2.0)` has the qualified
        // type mark as its own type — resolve the mark, not an object name.
        if n.kind() == SyntaxKind::Qualified {
            let tm = real_children(n)
                .iter()
                .find(|c| c.kind() == SyntaxKind::Name)
                .map(|c| self.text(c).to_ascii_lowercase());
            return tm.and_then(|tn| self.as_record(&tn));
        }
        let t = self.text(n);
        if t.contains('.') {
            // A field select of an INDEXED object (`C_V(0).a`, `arr(0).f`):
            // the element's record type, then the field's own type when
            // that is itself a record. Plain `sig.field` stays None here —
            // the field's scalar type must keep the predefined binop (the
            // unary path resolves field types via selected_field_record_type).
            return self.indexed_field_record_type(&t);
        }
        let base = t
            .split(|c: char| c == '(' || c.is_whitespace())
            .next()?
            .to_ascii_lowercase();
        if base.is_empty() {
            return None;
        }
        if let Some(id) = self.sig_id(&base) {
            if indexed {
                return self.sig_elem_rec.get(&id).cloned();
            }
            if sliced {
                return self.sig_arr_type.get(&id).cloned();
            }
            if let Some(rn) = self.sig_rec.get(&id) {
                return Some(rn.clone());
            }
            // An array-of-records operand keeps its OWN type mark (see
            // the bare-name arm above).
            if let Some(an) = self.sig_arr_type.get(&id) {
                return Some(an.clone());
            }
        }
        self.const_types
            .get(&base)
            .and_then(|ty| {
                // An indexed CONSTANT (`C_VECT(0)`) is an element of a
                // constant array — its type is the array's ELEMENT record.
                if indexed {
                    self.as_elem_record(ty)
                } else {
                    // A bare constant name keeps its own type mark: a record
                    // (via `as_record`) or an array-of-records (the array
                    // type mark itself, mirroring the signal path's
                    // `sig_arr_type` arm, so an infix call on a constant
                    // array dispatches to the array overload).
                    self.as_record(ty).or_else(|| {
                        let tn = ty.rsplit('.').next().unwrap_or(ty);
                        matches!(self.types.get(tn), Some(TypeInfo::Array { .. }))
                            .then(|| tn.to_string())
                    })
                }
            })
            .or_else(|| self.call_record_return_type(n.kind(), &base))
    }

    /// Record type of `base(i).field` where `base` is an array-of-records
    /// constant or signal: the element record type, then the field's own
    /// type mark when that is a record. `C_V(0).a` with `C_V : tvs_t` and
    /// `tv_t.a : cplx` yields `cplx` — the operand record type of a user
    /// record operator over constant array-element field selects.
    fn indexed_field_record_type(&self, t: &str) -> Option<String> {
        let (head, field) = t.rsplit_once('.')?;
        if !head.contains('(') {
            return None;
        }
        let hbase = head
            .split(|c: char| c == '(' || c.is_whitespace())
            .next()?
            .to_ascii_lowercase();
        if hbase.is_empty() {
            return None;
        }
        let rec = if let Some(id) = self.sig_id(&hbase) {
            self.sig_elem_rec.get(&id).cloned()
        } else {
            self.const_types
                .get(&hbase)
                .and_then(|ty| self.as_elem_record(ty))
        }?;
        let fty = self.rec_field_ty.get(&(rec, field.to_string()))?;
        self.as_record(fty)
    }

    /// Record type of a function-call operand: the callee's return type
    /// mark, when it names a record. `-conv_float(v)` is an operator over
    /// a record-returning call; with no return-type arm the operand type
    /// stays unresolved and the predefined unary op negates the packed
    /// record bits, which has no VHDL meaning. The mark is compared as a
    /// string against the overload formals' declared type names, so it
    /// works with item-specific `use` clauses that never merge the type
    /// itself into the unit's type table. Several candidates with
    /// different return marks stay unresolved (the wrong pick would
    /// hijack a predefined op).
    ///
    /// Only record marks answer: a scalar mark (`1.0 / conv_real(...)`
    /// — the callee returns `real`) must keep the predefined binop, the
    /// convention that keeps the design's real-math overloads from
    /// hijacking every scalar operation. Record-ness reads the merged
    /// field map, which carries every record type the design's packages
    /// declared — not just the ones this unit's type table merged.
    fn call_record_return_type(&self, kind: SyntaxKind, base: &str) -> Option<String> {
        let marks = self.call_return_marks(kind, base);
        let [ret] = marks.as_slice() else {
            return None;
        };
        self.rec_field_ty
            .keys()
            .any(|(r, _)| r.eq_ignore_ascii_case(ret))
            .then(|| ret.clone())
    }

    /// Distinct non-empty return marks of the same-name overloads a call
    /// to `base` can bind from the current scope's candidate tables
    /// (`func_cands` plus the design-wide `funcs_ce` mirror). Empty when
    /// the node is not a call or no overload names a return type.
    fn call_return_marks(&self, kind: SyntaxKind, base: &str) -> Vec<String> {
        if kind != SyntaxKind::Call {
            return Vec::new();
        }
        let mut cands: Vec<&FuncIr> = Vec::new();
        if let Some((_, c)) = self.func_cands(base) {
            cands.extend(c.iter());
        }
        if let Some(c) = self.funcs_ce.get(base) {
            cands.extend(c.iter().map(|f| &**f));
        }
        let mut marks: Vec<String> = Vec::new();
        for f in cands.iter() {
            let r = f.ret_ty.as_str();
            if !r.is_empty() && !marks.iter().any(|m| m == r) {
                marks.push(r.to_string());
            }
        }
        marks
    }

    /// The one candidate return mark of an ambiguous record-returning
    /// call operand that a bodied one-argument overload of `fname`
    /// accepts. Several qualifying marks (or none) leave the operand
    /// unresolved: the wrong pick would hijack the operator, and no
    /// qualifying mark means the call's record result has no overload
    /// to dispatch to.
    fn ambiguous_call_operand_mark(&self, n: &SyntaxNode, fname: &str) -> Option<String> {
        self.ambiguous_call_operand_mark_arity(n, fname, 1)
    }

    /// Binary sibling of [`Self::ambiguous_call_operand_mark`]: the one
    /// candidate return mark of a call operand that a bodied two-argument
    /// overload of `fname` accepts positionally.
    fn ambiguous_call_operand_mark_bin(&self, n: &SyntaxNode, fname: &str) -> Option<String> {
        self.ambiguous_call_operand_mark_arity(n, fname, 2)
    }

    fn ambiguous_call_operand_mark_arity(
        &self,
        n: &SyntaxNode,
        fname: &str,
        arity: usize,
    ) -> Option<String> {
        let t = self.text(n);
        let base = t
            .split(|c: char| c == '(' || c.is_whitespace())
            .next()?
            .to_ascii_lowercase();
        let mut qual: Option<String> = None;
        for m in self.call_return_marks(n.kind(), &base) {
            if !self
                .rec_field_ty
                .keys()
                .any(|(r, _)| r.eq_ignore_ascii_case(&m))
            {
                continue;
            }
            let takes = self
                .bodied_type_takers(fname, Some(&m), None)
                .into_iter()
                .filter(|f| f.args.len() == arity)
                .count();
            if takes == 0 {
                continue;
            }
            if qual.is_some() {
                return None;
            }
            qual = Some(m);
        }
        qual
    }

    pub(super) fn lower_unary_expr(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) -> Expr {
        let kids = real_children(e);
        let op_text = kids
            .iter()
            .find(|k| k.kind() == SyntaxKind::Punct || k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .unwrap_or_default();
        let operand = kids.iter().find(|k| is_expr_node(k.kind()));
        let Some(op) = vhdl_unop(&op_text) else {
            self.err(
                e.span(),
                format!("unsupported unary operator '{}'", op_text),
            );
            return Expr::Lit(Value::x(1));
        };
        match operand {
            Some(o) => {
                let oe = self.lower_expr(o, env);
                // A user-defined operator overload on a record-typed
                // operand (e.g. `-` on a record field whose type is
                // itself a record) must run as a call: the kernel's flat
                // Un negates the packed record bits, which has no VHDL
                // meaning. This must precede the `-literal` fold below —
                // a record CONSTANT lowers to a literal, and folding
                // `-lit` two's-complements the packed fields.
                if let Some(cname) = self.record_unary_op_call_name(&op_text, o) {
                    let arg_nodes = [o.clone()];
                    let shapes = self.call_shape_binds(&cname, std::slice::from_ref(&oe), &arg_nodes);
                    return Expr::Call {
                        name: cname,
                        args: vec![oe],
                        shapes,
                    };
                }
                // `-literal` is a signed universal integer: fold to a
                // signed-marked literal so ordered comparisons are
                // signed (`-1 >= 0` is false, not 4294967295 >= 0).
                // A real constant's 64 bits are an IEEE-754 pattern,
                // not an integer — negate the f64 (the integer path
                // turned `-MATH_PI` into the bit two's-complement
                // read as a real, 1.38e19, and the design's
                // angle-reduction walk never terminated).
                if op == UnOp::Neg {
                    if let Expr::Lit(v) = &oe {
                        if v.real {
                            if let Some(x) = v.to_f64() {
                                return Expr::Lit(Value::from_f64(-x));
                            }
                        } else if let Some(n) = v.to_u64() {
                            let w = v.width().max(1);
                            let mask = if w >= 64 { u64::MAX } else { (1u64 << w) - 1 };
                            let neg = (!(n & mask)).wrapping_add(1) & mask;
                            return Expr::Signed(Box::new(Expr::Lit(Value::from_u64(w, neg))));
                        }
                    }
                }
                Expr::Un {
                    op,
                    e: Box::new(oe),
                }
            }
            None => Expr::Lit(Value::x(1)),
        }
    }
}
