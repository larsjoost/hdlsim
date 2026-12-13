//! VHDL call lowering: `f(args)` in expression position. The callee
//! prelude (attribute callees, name/argument split), the sequential
//! early-return routes (const-rooted selected chains, `.all(i)` deref,
//! dotted callees, package-scope merges, constant-array element reads,
//! protected-object methods), and the fname dispatch (signal indexing,
//! shifts, conversions, resizes, operator symbols, aliases) — split out
//! of `expr.rs` to keep every function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    pub(super) fn lower_call(&mut self, e: &SyntaxNode, env: &HashMap<String, Value>) -> Expr {
        // An indexed chain rooted at a SIGNAL (`m(0)(i)`, `arr(i).field`,
        // `m(2)`) folds to nested Calls, and the callee extraction below
        // reads the FIRST Name child — for a call-of-call that is an index
        // argument, not the callee. The structural chain walker handles
        // these shapes (read and assign target alike). Inside a subprogram
        // body every local is a slot signal, so a signal-looking root is a
        // formal, function-local constant, or local array — the established
        // call lowering owns those (`lower_const_array_index` normalizes and
        // type-marks constant-table reads, which the structural walk does
        // not reproduce); the walk serves module-level composite chains.
        if self.fn_open_slot_lens.is_empty() && self.chain_root_is_signal(e, env) {
            if let Some(ex) = self.lower_selected_chain(e, env) {
                return ex;
            }
        }
        let kids = real_children(e);
        // `integer'image(x)` arrives as Call(Attr(Name integer, 'image), args).
        // The argument may itself be an attribute (`sig'last_value`, …), so
        // only the callee Attr is excluded — and only when it appears before
        // the callee Name (`a(a'high)` has the Attr as an *argument*).
        let name_pos0 = kids.iter().position(|k| k.kind() == SyntaxKind::Name);
        let attr_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Attr)
            .filter(|&i| name_pos0.is_none_or(|np| i < np));
        // A postfix index over a call result (`std_ulogic'image(x)(2)`) arrives
        // as a nested Call with the callee call as an expression child and no
        // Name/Attr callee: lower as element reads over the callee expression.
        if name_pos0.is_none() && attr_pos.is_none() {
            let exprs: Vec<&SyntaxNode> = kids.iter().filter(|k| is_expr_node(k.kind())).collect();
            if exprs.len() >= 2 {
                if let Some(ex) = self.postfix_elem_chain(&exprs, env) {
                    return ex;
                }
                let mut cur = self.lower_expr(exprs[0], env);
                // A call result indexed by the postfix suffix (`F(a, b)(1)`,
                // LRM 8.6): lower as constant element reads over the call's
                // array return value, not the single-bit fallback — the
                // fallback read one bit of the packed array and real-array
                // elements printed their raw bit patterns.
                if let Some(ex) = self.call_result_index_chain(cur.clone(), &exprs[1..], env) {
                    return ex;
                }
                for idx in &exprs[1..] {
                    let i = self.lower_expr(idx, env);
                    cur = Expr::Idx {
                        e: Box::new(cur),
                        i: Box::new(i),
                    };
                }
                return cur;
            }
        }
        if let Some(ex) = self.lower_attr_callee(e, env, &kids, attr_pos) {
            return ex;
        }
        let (name, _, arg_nodes, args, named) = self.call_callee_args(&kids, attr_pos, env);
        if named.is_empty() {
            if let Some(ex) = self.zero_formal_call_index(e, env, &name, &arg_nodes) {
                return ex;
            }
        }
        self.route_call(e, env, name, arg_nodes, args, &named)
    }

    /// The callee name, its last dotted segment, the argument nodes, the
    /// lowered arguments, and each argument's formal name (named
    /// association support, see `call_args.rs`). The callee is the first
    /// Name child (absent for attribute calls like `integer'image(x)`,
    /// where kids are [Attr, args...]); arguments are every other
    /// expression child — plain names included (`rising_edge(clk)`).
    fn call_callee_args(
        &mut self,
        kids: &[SyntaxNode],
        attr_pos: Option<usize>,
        env: &HashMap<String, Value>,
    ) -> (String, String, Vec<SyntaxNode>, Vec<Expr>, NamedArgs) {
        let name_pos = kids.iter().position(|k| k.kind() == SyntaxKind::Name);
        let name = name_pos.map(|i| self.text(&kids[i])).unwrap_or_default();
        let fname = name
            .rsplit('.')
            .next()
            .unwrap_or(name.as_str())
            .to_ascii_lowercase();
        let (arg_nodes, named) = match self.named_call_args(kids) {
            Some((nodes, named)) => (nodes, named),
            None => (
                kids.iter()
                    .enumerate()
                    .filter(|(i, k)| {
                        Some(*i) != name_pos && Some(*i) != attr_pos && is_expr_node(k.kind())
                    })
                    .map(|(_, k)| k.clone())
                    .collect(),
                Vec::new(),
            ),
        };
        let args: Vec<Expr> = arg_nodes.iter().map(|k| self.lower_expr(k, env)).collect();
        (name, fname, arg_nodes, args, named)
    }

    /// The sequential early-return routes after the callee/argument
    /// prelude, then the fname dispatch. The named-association formals
    /// ride along: only the user-subprogram dispatch (`plain_call`) binds
    /// by name — the earlier routes and the builtin fname routes keep the
    /// positional lowering.
    fn route_call(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        name: String,
        arg_nodes: Vec<SyntaxNode>,
        args: Vec<Expr>,
        named: &NamedArgs,
    ) -> Expr {
        let fname = name
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if let Some(ex) = self.const_chain_call(e, env, &name) {
            return ex;
        }
        if let Some(ex) = self.all_deref_index(&name, &fname, &args) {
            return ex;
        }
        let base_id = self.base_signal_id(&name, &fname);
        if base_id.is_none() && name.contains('.') {
            if let Some(ex) = self.dotted_callee_call(&name, &fname, &args) {
                return ex;
            }
        }
        self.merge_pkg_scope(&name, &fname);
        if base_id.is_none() && !args.is_empty() {
            if let Some(e) = self.lower_const_array_index(&fname, &args) {
                return e;
            }
        }
        if let Some(ex) = self.prot_member_call(&name, &args) {
            return ex;
        }
        if let Some(ex) = self.prot_self_call(&fname, &args) {
            return ex;
        }
        self.dispatch_call(base_id, fname, args, &arg_nodes, named, env)
    }

    /// Element-of-element reads over an array-of-arrays signal
    /// (`mx(0)(1)`, parser shape: nested Calls): the first index lowered
    /// to a row-word read; further postfix indexes stride into the row
    /// word by the row type's element width instead of nesting plain
    /// `Idx` (which reads a single bit of the row). Returns `None` when
    /// the base is not a signal-rooted row read — the caller keeps the
    /// nested-`Idx` lowering for attribute-call bases.
    fn postfix_elem_chain(
        &mut self,
        exprs: &[&SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let cur = self.lower_expr(exprs[0], env);
        let Expr::Idx { e: be, .. } = &cur else {
            return None;
        };
        let Expr::Sig(sid) = &**be else {
            return None;
        };
        let sid = *sid;
        let mut ty = self
            .sig_arr_type
            .get(&sid)
            .and_then(|tn| self.as_elem_array(tn))?;
        let mut out = cur;
        for (n, idx) in exprs[1..].iter().enumerate() {
            let Some(TypeInfo::Array {
                elem, elem_name, ..
            }) = self.types.get(&ty).cloned()
            else {
                return None;
            };
            let i = self.lower_expr(idx, env);
            out = Expr::Call {
                name: "$const_idx".into(),
                args: vec![out, i, Expr::Lit(Value::from_u64(32, elem.max(1) as u64))],
                shapes: Vec::new(),
            };
            let stepped =
                elem_name.filter(|en| matches!(self.types.get(en), Some(TypeInfo::Array { .. })));
            match (stepped, n + 2 < exprs.len()) {
                (Some(en), _) => ty = en,
                (None, true) => return None,
                (None, false) => {}
            }
        }
        Some(out)
    }

    /// Element reads over a lowered call result (`F(a, b)(i)`): when the
    /// callee's return type is an array (all visible overloads agree),
    /// lower as `$const_idx` chains stepping the element type, so real
    /// elements keep f64 and multi-bit elements address whole elements.
    /// Returns `None` for non-call roots or unresolved return types — the
    /// caller keeps the generic single-bit `Idx` fallback.
    fn call_result_index_chain(
        &mut self,
        cur: Expr,
        idxs: &[&SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let Expr::Call { name, .. } = &cur else {
            return None;
        };
        let fname = name.rsplit('.').next().unwrap_or(name);
        let fis = self.func_cands(fname)?.1;
        // Bodiless stubs carry a placeholder interface (empty ret type, no
        // formals) — their return type must not drive the chain lowering.
        if fis.is_empty() || fis.iter().any(|f| crate::ir::is_bodiless(&f.body)) {
            return None;
        }
        let ret_ty = &fis[0].ret_ty;
        if fis.iter().any(|f| &f.ret_ty != ret_ty) {
            return None;
        }
        let mut ty = ret_ty.clone();
        let mut out = cur;
        for (n, idx) in idxs.iter().enumerate() {
            let Some(TypeInfo::Array {
                elem, elem_name, ..
            }) = self.types.get(&ty).cloned()
            else {
                return None;
            };
            let i = self.lower_expr(idx, env);
            out = Expr::Call {
                name: "$const_idx".into(),
                args: vec![out, i, Expr::Lit(Value::from_u64(32, elem.max(1) as u64))],
                shapes: Vec::new(),
            };
            let stepped =
                elem_name.filter(|en| matches!(self.types.get(en), Some(TypeInfo::Array { .. })));
            match (stepped, n + 1 < idxs.len()) {
                (Some(en), _) => ty = en,
                (None, true) => return None,
                (None, false) => {}
            }
        }
        Some(out)
    }

    /// `F(i)` where every visible overload of `F` takes no formals: the
    /// call interpretation has no matching formal list, so the
    /// parenthesized suffix is an index over the zero-argument call result
    /// (LRM 8.6 indexed name whose prefix is a function call). Without
    /// this the index lowers as a silently dropped call argument and the
    /// whole array result reaches the consumer (`real'image(F(1))` read
    /// the array's low word). Array return types lower as `$const_idx`
    /// element reads (real elements keep f64); a non-array return keeps
    /// the legacy single-bit element read. Returns `None` when `name` is
    /// not a known zero-formal subprogram, leaving the plain-call path.
    fn zero_formal_call_index(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        name: &str,
        arg_nodes: &[SyntaxNode],
    ) -> Option<Expr> {
        if arg_nodes.is_empty() {
            return None;
        }
        let fname = name.rsplit('.').next().unwrap_or(name);
        let fis = self.func_cands(fname)?.1;
        // A bodiless spec stub registers as zero-formal when its interface
        // list didn't lower into formals (`ieee_proposed`'s decl-only
        // `to_*` family): the runtime dispatch must see the actual argument
        // to reject the stub and reach the built-in, so a stub candidate
        // disables the index rewrite exactly like a formal-bearing one.
        if fis.is_empty()
            || fis
                .iter()
                .any(|f| !f.args.is_empty() || crate::ir::is_bodiless(&f.body))
        {
            return None;
        }
        let mut ty = fis[0].ret_ty.clone();
        let mut cur = self.route_call(
            e,
            env,
            name.to_string(),
            Vec::new(),
            Vec::new(),
            &Vec::new(),
        );
        for (n, a) in arg_nodes.iter().enumerate() {
            let idx = self.lower_expr(a, env);
            let Some(TypeInfo::Array {
                elem, elem_name, ..
            }) = self.types.get(&ty).cloned()
            else {
                cur = Expr::Idx {
                    e: Box::new(cur),
                    i: Box::new(idx),
                };
                return Some(cur);
            };
            cur = Expr::Call {
                name: "$const_idx".into(),
                args: vec![cur, idx, Expr::Lit(Value::from_u64(32, elem.max(1) as u64))],
                shapes: Vec::new(),
            };
            let stepped =
                elem_name.filter(|en| matches!(self.types.get(en), Some(TypeInfo::Array { .. })));
            match (stepped, n + 1 < arg_nodes.len()) {
                (Some(en), _) => ty = en,
                (None, true) => return None,
                (None, false) => {}
            }
        }
        Some(cur)
    }

    /// `c_vec(0).f(0)` — a selected-name chain as the callee: the parser
    /// folds the prefix into one dotted Name, so only the call path sees
    /// it. Route const-rooted chains through the chain walker (it rejects
    /// function roots), which interleaves field and index segments over
    /// the constant's flat value — the same expression the runtime and
    /// const-eval already fold. Signal/alias roots keep their existing
    /// per-shape handling below.
    fn const_chain_call(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        name: &str,
    ) -> Option<Expr> {
        if !name.contains('.') {
            return None;
        }
        let root = name
            .split(['.', '('])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if root.is_empty() || !self.consts.contains_key(&root) || self.has_visible_fn(&root) {
            return None;
        }
        self.lower_selected_chain(e, env)
    }

    /// `.all(i)` dereference of an access-to-array: `L.all(i)` -> L(i).
    fn all_deref_index(&self, name: &str, fname: &str, args: &[Expr]) -> Option<Expr> {
        if fname != "all"
            || name.len() <= 4
            || name.as_bytes()[name.len() - 4] != b'.'
            || args.is_empty()
        {
            return None;
        }
        let prefix = &name[..name.len() - 4];
        let id = self.sig_id(prefix)?;
        Some(Expr::Idx {
            e: Box::new(Expr::Sig(id)),
            i: Box::new(args[0].clone()),
        })
    }

    /// A record/array-typed constant element read routes through
    /// `lower_const_array_index` below (`$const_idx` over the literal —
    /// the const-eval cannot see a materialized hidden signal).
    fn base_signal_id(&self, name: &str, fname: &str) -> Option<SigId> {
        self.sig_id(name).or_else(|| match self.aliases.get(fname) {
            Some(Expr::Sig(id)) => Some(*id),
            _ => None,
        })
    }

    /// Dotted callee `rec.field(args)` or `pkg_var.method(args)`: if the
    /// base names a signal/record or a package-level signal, this is a
    /// method call — lower as a plain call of the field name.
    fn dotted_callee_call(&mut self, name: &str, fname: &str, args: &[Expr]) -> Option<Expr> {
        let base = name.split('.').next().unwrap_or(name);
        // `rec.field(i)` where `field` is an array-typed field of a
        // record signal: index the field's slice. Emitting the method
        // call fallback here would call a function named after the
        // field (→ X at runtime) and drop the select entirely.
        if args.len() == 1 {
            if let Some(ex) = self.dotted_field_index(name, &args[0]) {
                return Some(ex);
            }
        }
        if self.sig_id(base).is_some()
            || self.pkg_sig_types.contains_key(&base.to_ascii_lowercase())
        {
            return Some(Expr::Call {
                name: fname.to_string(),
                args: args.to_vec(),
                shapes: Vec::new(),
            });
        }
        None
    }

    /// `rec.f1.f2(i)` on a record-typed signal: walk the dotted field
    /// path, narrowing each segment to its field's slice of the flat
    /// record vector (first field = MSB), then index the final field's
    /// span. `None` falls through to the method-call fallback.
    fn dotted_field_index(&self, path: &str, k: &Expr) -> Option<Expr> {
        let mut segs = path.split('.');
        let base = segs.next()?;
        let id = self.sig_id(base)?;
        let mut cur = Expr::Sig(id);
        let mut tn = self.sig_rec.get(&id).cloned()?;
        let path_segs: Vec<&str> = segs.collect();
        if path_segs.is_empty() {
            return None;
        }
        let last = path_segs.len() - 1;
        for (pos, seg) in path_segs.iter().enumerate() {
            let fl = seg.to_ascii_lowercase();
            let Some(TypeInfo::Record { fields, .. }) = self.types.get(&tn) else {
                return None;
            };
            let total: usize = fields.iter().map(|f| f.1).sum();
            let mut run = 0usize;
            let mut hit: Option<(usize, usize, usize)> = None;
            for (idx, (fn_, w, _)) in fields.iter().enumerate() {
                let lsb = total - run - w;
                run += w;
                if fn_.to_ascii_lowercase() == fl {
                    hit = Some((idx, lsb, *w));
                    break;
                }
            }
            let (idx, lsb, w) = hit?;
            let sel = Expr::Sel {
                e: Box::new(cur),
                msb: Box::new(Expr::Lit(Value::from_u64(32, (lsb + w - 1) as u64))),
                lsb: Box::new(Expr::Lit(Value::from_u64(32, lsb as u64))),
            };
            if pos == last {
                return self.field_elem_expr(sel, &tn, idx, &fl, w, k);
            }
            cur = sel;
            tn = self.rec_field_ty.get(&(tn.clone(), fl.clone()))?.clone();
        }
        None
    }

    /// Value-bit addressing of element `k` within field `idx`'s span
    /// (`[lsb, lsb+w)` of the flat record vector). A raw `Idx` is exact
    /// for a descending field from 0 with 1-bit elements; anything else
    /// remaps through the field's recorded shape, same convention as
    /// `elem_sel` on a plain signal (first declared field is the record's
    /// MSB, so ascending fields address mirrored).
    fn field_elem_expr(
        &self,
        sel: Expr,
        tn: &str,
        idx: usize,
        fname: &str,
        fw: usize,
        k: &Expr,
    ) -> Option<Expr> {
        let asc = match self.types.get(tn) {
            Some(TypeInfo::Record { field_asc, .. }) => field_asc.get(idx).copied().flatten(),
            _ => None,
        };
        let key = (tn.to_string(), fname.to_string());
        let ew = self
            .rec_field_ty
            .get(&key)
            .and_then(|t| self.array_elem_width(t))
            .unwrap_or(1)
            .max(1) as u64;
        let (flo, _) = self
            .rec_field_dims
            .get(&key)
            .and_then(|d| d.first().copied())
            .unwrap_or((0, fw));
        if !asc.unwrap_or(false) && flo == 0 && ew == 1 {
            return Some(Expr::Idx {
                e: Box::new(sel),
                i: Box::new(k.clone()),
            });
        }
        let off = || Expr::Bin {
            op: BinOp::Sub,
            l: Box::new(k.clone()),
            r: Box::new(Expr::Lit(Value::from_u64(32, flo.max(0) as u64))),
        };
        let (msb, flsb) =
            super::part_sel::field_elem_window(off(), off(), fw as u64, ew, asc.unwrap_or(false));
        Some(Expr::Sel {
            e: Box::new(sel),
            msb: Box::new(msb),
            lsb: Box::new(flsb),
        })
    }

    /// Fully-qualified call `work.pkg.f(...)` with no `use` clause for pkg:
    /// pull the package's subprogram into scope so the call resolves (and
    /// can be const-evaluated in a constant initializer).
    fn merge_pkg_scope(&mut self, name: &str, fname: &str) {
        if self.has_visible_fn(fname) || !name.contains('.') {
            return;
        }
        let parts: Vec<&str> = name.split('.').collect();
        if parts.len() < 3 {
            return;
        }
        let unit = parts[parts.len() - 2].to_ascii_lowercase();
        if let Some(p) = self.pkgs.get(&unit).cloned() {
            self.merge_package(&p, Some(fname), false);
        }
    }

    /// `obj.m(args)` on a protected-type object → `$method::t::m(obj, …)`.
    /// `None` falls through to the remaining routes.
    fn prot_member_call(&mut self, name: &str, args: &[Expr]) -> Option<Expr> {
        let dot = name.find('.')?;
        let (base, m) = (&name[..dot], name[dot + 1..].to_ascii_lowercase());
        if let Some(id) = self.sig_id(base) {
            let t = self.sig_prot.get(&id).cloned()?;
            let is_method = self
                .prot_types
                .get(&t)
                .is_some_and(|p| p.methods.contains(&m));
            if is_method {
                let mut args2 = vec![Expr::Sig(id)];
                args2.extend(args.iter().cloned());
                return Some(Expr::Call {
                    name: format!("$method::{}::{}", t, m),
                    args: args2,
                    shapes: Vec::new(),
                });
            }
            // Unknown member on a protected object — or any member of
            // a protected type from a use'd package: placeholder.
            return Some(Expr::Lit(Value::x(32)));
        }
        if let Some(tn) = self.pkg_sig_types.get(base) {
            // Package-level shared variable of protected type: placeholder.
            return matches!(self.types.get(tn), Some(TypeInfo::Handle))
                .then(|| Expr::Lit(Value::x(32)));
        }
        let t = self.prot_body_ctx.clone()?;
        // `st.field(args)` rooted at a protected-type state variable:
        // placeholder (not simulated).
        self.prot_types
            .get(&t)
            .is_some_and(|pt| {
                pt.fields
                    .iter()
                    .any(|(n, _, _, _)| n.eq_ignore_ascii_case(base))
            })
            .then(|| Expr::Lit(Value::x(32)))
    }

    /// Bare `m(args)` inside a protected-type body → self-call on `$this`.
    fn prot_self_call(&mut self, fname: &str, args: &[Expr]) -> Option<Expr> {
        let t = self.prot_body_ctx.clone()?;
        if !self
            .prot_types
            .get(&t)
            .is_some_and(|p| p.methods.iter().any(|m| m == fname))
        {
            return None;
        }
        let mut args2 = vec![Expr::Call {
            name: "$this".into(),
            args: vec![],
            shapes: Vec::new(),
        }];
        args2.extend(args.iter().cloned());
        Some(Expr::Call {
            name: format!("$method::{}::{}", t, fname),
            args: args2,
            shapes: Vec::new(),
        })
    }
}
