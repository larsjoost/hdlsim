//! VHDL call lowering: `f(args)` in expression position. The callee
//! prelude (attribute callees, name/argument split), the sequential
//! early-return routes (const-rooted selected chains, `.all(i)` deref,
//! dotted callees, package-scope merges, constant-array element reads,
//! protected-object methods), and the fname dispatch (signal indexing,
//! shifts, conversions, resizes, operator symbols, aliases) — split out
//! of `expr.rs` to keep every function at its standards baseline.

use super::dispatch_shift::lit_dim_pairs;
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
        // A Name child that FOLLOWS an expression child is a postfix
        // index, not a callee (`C_TEST_VECTOR(0)(i)`: the inner Call is
        // the callee expression, the trailing Name is the runtime index).
        // Treating it as a callee dispatched the postfix read as a call
        // to the index name, indexing the loop variable by the row read.
        let name_pos0 = name_pos0.filter(|&np| !kids[..np].iter().any(|k| is_expr_node(k.kind())));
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
        if attr_pos.is_none() {
            if let Some(ex) = self.unwrapped_attr_dim_call(&kids, env) {
                return ex;
            }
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
        // An unhandled attribute callee (`T'value(x)`, where
        // `lower_attr_callee` returned None) owns the call: the first Name
        // child is an ARGUMENT, not the callee, so the designator stays
        // empty — the same shape as `m'range(2)` with a literal argument.
        let name_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Name)
            .filter(|_| attr_pos.is_none());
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

    fn subprogram_indexed_field_chain(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        name: &str,
    ) -> Option<Expr> {
        if self.fn_open_slot_lens.is_empty() || !name.contains(").") {
            return None;
        }
        let root = name.split(['.', '(']).next()?.to_ascii_lowercase();
        self.sig_id(&root)?;
        self.lower_selected_chain(e, env)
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
        if let Some(ex) = self.subprogram_indexed_field_chain(e, env, &name) {
            return ex;
        }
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
        // A callee name carrying a parenthesized component (`c(1).t`,
        // `min.x((0))`) is an indexed/selected chain, not a simple function
        // designator — the chain machinery owns those shapes (best-effort),
        // so the unknown-callee error must not fire on their last segment.
        let callee_indexed = name.contains('(');
        self.dispatch_call(
            base_id,
            fname,
            args,
            &arg_nodes,
            named,
            env,
            e.span(),
            callee_indexed,
        )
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
        // A constant root (`const_arr(a)(b)` over an array-of-array
        // CONSTANT): the base lowers to a `$const_idx` row read, and the
        // postfix index strides the row by the row type's element width —
        // the single-bit `Idx` fallback read one bit of the row word
        // (`C_TEST_VECTOR(1)(1)` of a natural-matrix constant read bit 1
        // of the row's first element).
        if matches!(&cur, Expr::Call { name, .. } if name == crate::internal_names::FUNC_CONST_IDX)
        {
            return self.postfix_const_chain(cur, exprs, env);
        }
        // A shape-bound formal's element window (`g(k)(r, c)` on an
        // array-of-arrays formal: the first level lowered to the mirrored
        // `Sel` window over the formal — `flat_index_call`'s formal arm).
        // The trailing indexes address the ELEMENT type: flatten each
        // group of the element type's index dimensions to one flat
        // ordinal and stride by `$const_idx` (the canonical image's
        // element window), stepping the walked type per level. The
        // single-bit nested-`Idx` fallback read bit `r` then bit `c` of
        // the 6-bit row instead of its (r, c) element.
        if let Expr::Sel { e: be, .. } = &cur {
            if let Expr::Sig(sid) = &**be {
                if let Some(out) = self.postfix_sel_elem_chain(cur.clone(), *sid, exprs, env) {
                    return Some(out);
                }
            }
        }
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
                name: crate::internal_names::FUNC_CONST_IDX.into(),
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

    /// The Sel-window arm of [`Self::postfix_elem_chain`]: the base's first
    /// index group lowered to the mirrored `Sel` element window over a
    /// shape-bound formal (`flat_index_call`'s formal arm). The trailing
    /// index groups address the element type the window selects: each group
    /// of the element type's `ndims` indexes flattens to one flat ordinal
    /// (the element type's recorded dims), and the read strides the
    /// canonical value image by `$const_idx`, stepping the walked type per
    /// level. `None` keeps the caller's fallback (unconstrained element
    /// types, a shorter chain than the type's index dimensions).
    fn postfix_sel_elem_chain(
        &mut self,
        cur: Expr,
        sid: SigId,
        exprs: &[&SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        // The `Sel` applied one index group to the formal's own type, so the
        // addressed type is its element type — the same step the Idx-rooted
        // arm derives. A formal records its type mark on `sig_type` (shape
        // binds), a declared object on `sig_arr_type`; try both.
        let mut ty = self
            .sig_arr_type
            .get(&sid)
            .cloned()
            .or_else(|| self.sig_type.get(&sid).cloned())
            .and_then(|tn| self.as_elem_array(&tn))?;
        let mut out = cur;
        let mut n = 0;
        while n < exprs.len() - 1 {
            let Some(TypeInfo::Array {
                elem,
                elem_name,
                dims,
                ndims,
                ..
            }) = self.types.get(&ty).cloned()
            else {
                return None;
            };
            let take = if dims.is_empty() { 0 } else { ndims.max(1) };
            if take == 0 || n + take > exprs.len() - 1 {
                return None;
            }
            let group: Vec<Expr> = exprs[1 + n..1 + n + take]
                .iter()
                .map(|g| self.lower_expr(g, env))
                .collect();
            let pairs = lit_dim_pairs(&dims);
            let ord = self.fold_flat_args(&group, &pairs);
            out = Expr::Call {
                name: crate::internal_names::FUNC_CONST_IDX.into(),
                args: vec![out, ord, Expr::Lit(Value::from_u64(32, elem.max(1) as u64))],
                shapes: Vec::new(),
            };
            let stepped =
                elem_name.filter(|en| matches!(self.types.get(en), Some(TypeInfo::Array { .. })));
            match (stepped, n + take < exprs.len() - 1) {
                (Some(en), _) => ty = en,
                (None, true) => return None,
                (None, false) => {}
            }
            n += take;
        }
        Some(out)
    }

    /// The constant-root arm of [`Self::postfix_elem_chain`]: the base
    /// lowered to a `$const_idx` read over an array-of-array CONSTANT
    /// (`const_arr(a)(b)`). Each postfix index strides the currently
    /// addressed level by its element width (`$const_idx` chain), the
    /// walked type stepping to the element type per level exactly like
    /// the signal-rooted walk. The root const's type mark comes from the
    /// base syntax's designator (`const_types`); the number of indexes
    /// `exprs[0]` already applied is its postfix nesting depth.
    fn postfix_const_chain(
        &mut self,
        base: Expr,
        exprs: &[&SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let root_ty = {
            let designator = self.postfix_root_designator(exprs[0])?;
            let tn = self
                .const_types
                .get(&designator.to_ascii_lowercase())
                .cloned()?;
            let mut ty = tn;
            for _ in 0..self.postfix_index_depth(exprs[0]) {
                let en = match self.types.get(&ty)? {
                    TypeInfo::Array { elem_name, .. } => elem_name.clone()?,
                    _ => return None,
                };
                ty = en;
            }
            ty
        };
        let mut ty = root_ty;
        let mut out = base;
        for (n, idx) in exprs[1..].iter().enumerate() {
            let Some(TypeInfo::Array {
                elem, elem_name, ..
            }) = self.types.get(&ty).cloned()
            else {
                return None;
            };
            let i = self.lower_expr(idx, env);
            out = Expr::Call {
                name: crate::internal_names::FUNC_CONST_IDX.into(),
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

    /// The postfix nesting depth of an index chain node: `m(a)(b)` nests
    /// one Call per applied index, the innermost carrying the designator
    /// Name.
    fn postfix_index_depth(&self, e: &SyntaxNode) -> usize {
        let mut depth = 0;
        let mut cur = e.clone();
        loop {
            let kids = real_children(&cur);
            let expr_kids: Vec<_> = kids.iter().filter(|k| is_expr_node(k.kind())).collect();
            let has_callee = kids
                .iter()
                .any(|k| matches!(k.kind(), SyntaxKind::Name | SyntaxKind::Attr))
                && depth == 0;
            let inner = expr_kids.first().map(|n| (*n).clone());
            match inner {
                Some(n) if !has_callee && n.kind() == SyntaxKind::Call => {
                    depth += 1;
                    cur = n;
                }
                _ => {
                    depth += 1;
                    break;
                }
            }
        }
        depth
    }

    /// The root designator of a postfix index chain: descend the nested
    /// Calls to the innermost one and read its first Name child
    /// (`work.pkg.c_arr(0)(1)` → `c_arr`).
    fn postfix_root_designator(&self, e: &SyntaxNode) -> Option<String> {
        let mut cur = e.clone();
        loop {
            let kids = real_children(&cur);
            let name = kids
                .iter()
                .find(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k));
            let inner = kids
                .iter()
                .find(|k| is_expr_node(k.kind()) && k.kind() == SyntaxKind::Call)
                .cloned();
            match (name, inner) {
                (Some(n), _) if !n.is_empty() => {
                    return Some(n.rsplit('.').next().unwrap_or(&n).to_string());
                }
                (_, Some(next)) => cur = next,
                _ => return None,
            }
        }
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
                name: crate::internal_names::FUNC_CONST_IDX.into(),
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
                name: crate::internal_names::FUNC_CONST_IDX.into(),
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
}
