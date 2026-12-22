//! Attribute and type-mark expression forms: `name'attr` (dim folds on
//! objects/signals/fields/aliases, event edges, placeholders), qualified
//! expressions `type_mark'(expr)` (conversion vs. record-aggregate
//! construction), and attribute-callee call forms (`A'length(1)`,
//! `integer'image(x)`, `type'val(x)`). Split out of `expr.rs` to keep every
//! function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Qualified expression `type_mark'(expr)` — a type conversion:
    /// lower the operand (the target type only matters for width, which
    /// the operand already carries).
    pub(super) fn lower_qualified(&mut self, e: &SyntaxNode, env: &HashMap<String, Value>) -> Expr {
        let kids = real_children(e);
        let rest = &kids[1..];
        // A qualified *aggregate* (`T'(field => v, others => x)`) is a
        // construction, not a conversion. The parser folds the
        // parenthesized element list directly into this node (no inner
        // Aggregate), so the detection is an element-association arrow
        // (`=` immediately followed by `>`) — a lone `=` (comparison
        // inside `boolean'(a = b)`) is not an aggregate.
        let is_aggregate = kids.windows(3).any(|w| {
            w[1].kind() == SyntaxKind::Punct
                && self.text(&w[1]) == "="
                && w[2].kind() == SyntaxKind::Punct
                && self.text(&w[2]) == ">"
        }) || rest.iter().any(|k| k.kind() == SyntaxKind::Others);
        if is_aggregate {
            let tn = self.qualified_mark(&kids);
            if matches!(
                self.types.get(&tn),
                Some(TypeInfo::Array { .. }) | Some(TypeInfo::Vector { .. })
            ) {
                return self.qualified_array_agg(&kids, env);
            }
            return self.qualified_record_agg(&kids, env);
        }
        // A qualified *positional* aggregate (`REAL_ARR_3'(X, Y, Z)`,
        // `COMPLEX'(Z.RE, -Z.IM)`) is a construction too: no arrow, but the
        // type mark is an array or record and the parens hold two or more
        // comma-separated elements. The conversion fallback would lower
        // only the first element. A single-element list (`T'(x)`) is a
        // plain conversion and keeps that path (string qualifiers set the
        // ASCII context there).
        let tn = self.qualified_mark(&kids);
        let is_ty = self.types.get(&tn).cloned();
        let ty_takes_list = matches!(
            is_ty,
            Some(TypeInfo::Array { .. }) | Some(TypeInfo::Record { .. })
        );
        if ty_takes_list {
            let expr_count = kids.iter().filter(|k| is_expr_node(k.kind())).count();
            if expr_count >= 2 {
                return if matches!(is_ty, Some(TypeInfo::Record { .. })) {
                    self.qualified_record_agg(&kids, env)
                } else {
                    self.qualified_array_agg(&kids, env)
                };
            }
        }
        match rest.iter().find(|k| is_expr_node(k.kind())) {
            Some(k) => {
                // `string'("-")` — the qualifier forces the operand's
                // type: string-typed marks lower alphabet characters
                // as ASCII text, not 1-bit std_logic values.
                let saved = self.str_ctx;
                if kids.first().is_some_and(|tm| self.string_typed(tm)) {
                    self.str_ctx = true;
                }
                let ex = self.lower_expr(k, env);
                self.str_ctx = saved;
                ex
            }
            None => Expr::Lit(Value::x(32)),
        }
    }

    /// A qualified record aggregate folds like a typed record
    /// constant: resolve the type mark, skip the type mark and
    /// the paren puncts, and run the shared field scan. Array-
    /// qualified aggregates (`T'(1, 2)`, `s'(1 to N => ' ')`)
    /// keep the placeholder — unconstrained array length needs
    /// the decl constraint this node does not carry.
    fn qualified_record_agg(&mut self, kids: &[SyntaxNode], env: &HashMap<String, Value>) -> Expr {
        let tn = kids
            .first()
            .map(|k| self.kw(k))
            .unwrap_or_default()
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_string();
        if let Some(TypeInfo::Record { .. }) = self.types.get(&tn).cloned() {
            let fields = self.record_fields_of_type(&tn);
            let start = kids
                .iter()
                .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "(")
                .map(|p| p + 1)
                .unwrap_or(1);
            let end = kids
                .last()
                .filter(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ")")
                .map(|_| kids.len() - 1)
                .unwrap_or(kids.len());
            if !fields.is_empty() && start < end {
                return self.record_agg_kids(&kids[start..end], &tn, &fields, env);
            }
        }
        Expr::Lit(Value::x(32))
    }

    /// A qualified positional array aggregate `T'(a, b, c)`: the elements
    /// in source order, each lowered at its own width (element 0 = the
    /// MSB end, the array packing convention). The parser folds the
    /// parenthesized list into the qualified node, so the elements are
    /// the expression children between the parens.
    /// The type mark of a qualified expression: the leading name, compared
    /// by its bare segment (a selected mark `work.pkg.ty` names the same
    /// declared type as the bare `ty` the types map is keyed by).
    fn qualified_mark(&self, kids: &[SyntaxNode]) -> String {
        kids.first()
            .map(|k| self.kw(k))
            .unwrap_or_default()
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn qualified_array_agg(&mut self, kids: &[SyntaxNode], env: &HashMap<String, Value>) -> Expr {
        let start = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "(")
            .map(|p| p + 1)
            .unwrap_or(1);
        let end = kids
            .last()
            .filter(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ")")
            .map(|_| kids.len() - 1)
            .unwrap_or(kids.len());
        let saved_inner_w = self.agg_target_w.take();
        let mut parts: Vec<Expr> = Vec::new();
        let inner = &kids[start..end];
        // Named association (`0 => ad`): the value follows `=>`, skip the
        // index expression before it.
        let mut skip_until_arrow = false;
        for (i, k) in inner.iter().enumerate() {
            if skip_until_arrow {
                if k.kind() == SyntaxKind::Punct && self.text(k) == ">" {
                    skip_until_arrow = false;
                }
                continue;
            }
            if k.kind() == SyntaxKind::Punct && self.text(k) == "=" {
                // Peek ahead: `=>` means named assoc, skip to value.
                if inner
                    .get(i + 1)
                    .is_some_and(|n| n.kind() == SyntaxKind::Punct && self.text(n) == ">")
                {
                    skip_until_arrow = true;
                    continue;
                }
            }
            if is_expr_node(k.kind()) && k.kind() != SyntaxKind::Others {
                // Named association `0 => ad`: the choice expression
                // immediately followed by `=` `>` selects the element —
                // it is not a part. Emitting it padded the concat with a
                // 32-bit index word (33-bit value for `unsigned'(0 => ad)`)
                // that the old keep-low resize masked by truncation.
                let next_is_arrow = inner
                    .get(i + 1)
                    .is_some_and(|n| n.kind() == SyntaxKind::Punct && self.text(n) == "=")
                    && inner
                        .get(i + 2)
                        .is_some_and(|n| n.kind() == SyntaxKind::Punct && self.text(n) == ">");
                if next_is_arrow {
                    skip_until_arrow = true;
                    continue;
                }
                parts.push(self.lower_expr(k, env));
            }
        }
        self.agg_target_w = saved_inner_w;
        if parts.is_empty() {
            return Expr::Lit(Value::x(32));
        }
        Expr::Concat(parts)
    }

    /// `name'attr` — only 'length/'high/'low/'range supported statically.
    pub(super) fn lower_attr(&mut self, e: &SyntaxNode) -> Expr {
        let Some((bn, attr)) = self.attr_parts(e) else {
            return Expr::Lit(Value::x(1));
        };
        let kids = real_children(e);
        match attr.as_str() {
            "length" | "high" | "low" | "left" | "right" => {
                self.lower_bound_attr(&kids, &bn, &attr)
            }
            // `s'range` in expression position is only meaningful in a
            // for-spec (handled there); as a value it is X.
            "range" | "reverse_range" => Expr::Lit(Value::x(32)),
            // Report/simulation attributes: placeholder, no warning.
            "path_name" | "instance_name" | "last_event" | "image" | "reverse_image"
            | "encoding" | "max_wire_delay" | "subtype" | "simple_name" | "driving"
            | "driving_value" => Expr::Lit(Value::x(32)),
            // `sig'quiet` = no event this delta; `sig'active` = event.
            "quiet" => self.quiet_attr(&bn),
            "active" | "transaction" => self.edge_attr(&bn),
            "ascending" => Expr::Lit(Value::from_u64(1, 1)),
            // `sig'last_value` — value before the current delta.
            "last_value" => self.prev_attr(e, &bn, &attr),
            // `sig'delayed(T)` — value at time T ago: a $delayed call.
            "delayed" => self.delayed_attr(e, &bn),
            // `sig'stable` — no event this delta: NOT (rising OR falling).
            "stable" => self.stable_attr(e, &bn, &attr),
            // `sig'event` — true on any value change of sig this delta:
            // rising OR falling edge (scalar signals).
            "event" => self.event_attr(e, &bn, &attr),
            _ => {
                // User-declared attributes (`attribute a : T;`) have no
                // tracked value; X without a warning.
                if self.attr_decls.contains(&attr) {
                    return Expr::Lit(Value::x(32));
                }
                self.warn_attr(e, &bn, &attr)
            }
        }
    }

    /// The attribute's base object name and attribute identifier.
    fn attr_parts(&self, e: &SyntaxNode) -> Option<(String, String)> {
        let kids = real_children(e);
        let base = kids.iter().find(|k| k.kind() == SyntaxKind::Name)?;
        let attr = kids
            .iter()
            .rfind(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))?;
        Some((self.text(base), attr))
    }

    /// The dimension-bound arm of [`Self::lower_attr`]:
    /// `base(idx…)'length(n)` — the attribute applies to the postfix
    /// read's ELEMENT type, not the base object: walk the base's type one
    /// array level per index group and fold the bound from that element
    /// type's static dims.
    fn lower_bound_attr(&mut self, kids: &[SyntaxNode], bn: &str, attr: &str) -> Expr {
        if let (Some(np), Some(ap)) = (
            kids.iter().position(|k| k.kind() == SyntaxKind::Name),
            kids.iter().rposition(|k| k.kind() == SyntaxKind::Ident),
        ) {
            let dim = kids[ap + 1..]
                .iter()
                .find(|k| is_expr_node(k.kind()))
                .map(|d| self.lower_expr(d, &HashMap::new()))
                .and_then(|de| self.ce_env(&de, &HashMap::new()))
                .and_then(|v| v.to_u64())
                .unwrap_or(1) as usize;
            let suffix: Vec<&SyntaxNode> = kids[np + 1..ap].iter().collect();
            if let Some(ex) = self.elem_dim_attr(bn, &suffix, attr, dim) {
                return ex;
            }
        }
        // The bare-object flow stays with obj_dim_attr: its SigAttr form is
        // answered by the const-eval frame AND the runtime shape bind, so
        // `formal'length` inside a function folds in const-eval too (a shape
        // slot read here would X — const-eval binds no shape slots). The
        // per-dim slot reads live in attr_dim_call's explicit-dim form only.
        self.obj_dim_attr(bn, attr)
    }

    /// `sig'delayed(T)` — value at time T ago: a `$delayed` call.
    fn delayed_attr(&mut self, e: &SyntaxNode, bn: &str) -> Expr {
        let kids = real_children(e);
        let arg = kids.iter().rev().find(|k| is_expr_node(k.kind())).cloned();
        let t = arg
            .map(|a| self.lower_expr(&a, &self.consts.clone()))
            .unwrap_or_else(|| Expr::Lit(Value::from_u64(64, 0)));
        let sig = self.sig_id(bn).unwrap_or(0);
        Expr::Call {
            name: crate::internal_names::FUNC_DELAYED.into(),
            args: vec![Expr::Sig(sig), t],
            shapes: Vec::new(),
        }
    }

    /// `sig'quiet` = no event this delta.
    fn quiet_attr(&self, bn: &str) -> Expr {
        if let Some(id) = self.sig_id(bn) {
            return Expr::Un {
                op: UnOp::Not,
                e: Box::new(self.edge_event_expr(id)),
            };
        }
        Expr::Lit(Value::x(1))
    }

    /// `sig'active` / `sig'transaction` = event this delta.
    fn edge_attr(&self, bn: &str) -> Expr {
        if let Some(id) = self.sig_id(bn) {
            return self.edge_event_expr(id);
        }
        Expr::Lit(Value::x(1))
    }

    /// `sig'last_value` — value before the current delta.
    fn prev_attr(&mut self, e: &SyntaxNode, bn: &str, attr: &str) -> Expr {
        if let Some(id) = self.sig_id(bn) {
            return Expr::Prev(Box::new(Expr::Sig(id)));
        }
        self.warn_attr(e, bn, attr)
    }

    /// `sig'stable` — no event this delta: NOT (rising OR falling).
    fn stable_attr(&mut self, e: &SyntaxNode, bn: &str, attr: &str) -> Expr {
        if let Some(id) = self.sig_id(bn) {
            return Expr::Un {
                op: UnOp::Not,
                e: Box::new(self.edge_event_expr(id)),
            };
        }
        self.warn_attr(e, bn, attr)
    }

    /// `sig'event` — true on any value change of sig this delta:
    /// rising OR falling edge (scalar signals).
    fn event_attr(&mut self, e: &SyntaxNode, bn: &str, attr: &str) -> Expr {
        if let Some(id) = self.sig_id(bn) {
            return self.edge_event_expr(id);
        }
        self.warn_attr(e, bn, attr)
    }

    /// Rising OR falling edge of a scalar signal this delta.
    fn edge_event_expr(&self, id: SigId) -> Expr {
        let s = || Box::new(Expr::Sig(id));
        Expr::Bin {
            op: BinOp::LogOr,
            l: Box::new(Expr::Rising(s())),
            r: Box::new(Expr::Falling(s())),
        }
    }

    /// Unsupported attribute on an unknown base: warn, X.
    fn warn_attr(&mut self, e: &SyntaxNode, bn: &str, attr: &str) -> Expr {
        self.warn(
            e.span(),
            format!("attribute '{}\\'{}' not supported; X", bn, attr),
        );
        Expr::Lit(Value::x(1))
    }

    /// Call with an attribute callee: `integer'image(x)` arrives as
    /// Call(Attr(Name integer, 'image), args). `None` keeps the plain
    /// callee path below.
    pub(super) fn lower_attr_callee(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        kids: &[SyntaxNode],
        attr_pos: Option<usize>,
    ) -> Option<Expr> {
        let ap = attr_pos?;
        let ak = real_children(&kids[ap]);
        let attr_name = ak
            .iter()
            .rfind(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .unwrap_or_default();
        // Type mark the attribute is applied to (`boolean'image`,
        // `A'length(1)`'s base, …).
        let prefix = ak
            .iter()
            .find(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.kw(k))
            .unwrap_or_default();
        if matches!(
            attr_name.as_str(),
            "length" | "high" | "low" | "left" | "right" | "ascending"
        ) {
            return self.attr_dim_call(kids, ap, &ak, env, &attr_name);
        }
        // `s'delayed(T)` arrives as Call(Attr(Name s, 'delayed), T).
        if attr_name == "delayed" {
            let sig = self.sig_id(&prefix).unwrap_or(0);
            let arg = kids
                .iter()
                .enumerate()
                .find(|(i, k)| *i != ap && is_expr_node(k.kind()))
                .map(|(_, k)| self.lower_expr(k, env));
            let t = arg.unwrap_or_else(|| Expr::Lit(Value::from_u64(64, 0)));
            return Some(Expr::Call {
                name: crate::internal_names::FUNC_DELAYED.into(),
                args: vec![Expr::Sig(sig), t],
                shapes: Vec::new(),
            });
        }
        if attr_name == "image" {
            if let Some(arg) = kids
                .iter()
                .enumerate()
                .find(|(i, k)| *i != ap && is_expr_node(k.kind()))
                .map(|(_, k)| k)
            {
                return Some(self.attr_image_expr(arg, env, &prefix));
            }
        }
        // `type'val(x)` / `type'pos(x)` — numeric identity, but 'val takes
        // the prefix type's width (character'val(65) is 8 bits). Only take
        // this path when the argument resolves in the current scope — a
        // bare name that does not (e.g. an entity-declared enum literal
        // used in an architecture) keeps the old call fallback.
        if attr_name == "val" || attr_name == "pos" {
            return self.attr_val_pos_call(e, env, kids, ap, &ak, &attr_name);
        }
        None
    }
}
