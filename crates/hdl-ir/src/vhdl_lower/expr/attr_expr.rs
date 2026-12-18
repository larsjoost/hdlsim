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
        let kids = real_children(e);
        let base = kids.iter().find(|k| k.kind() == SyntaxKind::Name);
        let attr = kids
            .iter()
            .rfind(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k));
        let Some(attr) = attr else {
            return Expr::Lit(Value::x(1));
        };
        let Some(b) = base else {
            return Expr::Lit(Value::x(1));
        };
        let bn = self.text(b);
        match attr.as_str() {
            "length" | "high" | "low" | "left" | "right" => self.obj_dim_attr(&bn, &attr),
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
            "delayed" => {
                let kids = real_children(e);
                let arg = kids.iter().rev().find(|k| is_expr_node(k.kind())).cloned();
                let t = arg
                    .map(|a| self.lower_expr(&a, &self.consts.clone()))
                    .unwrap_or_else(|| Expr::Lit(Value::from_u64(64, 0)));
                let sig = self.sig_id(&bn).unwrap_or(0);
                Expr::Call {
                    name: "$delayed".into(),
                    args: vec![Expr::Sig(sig), t],
                    shapes: Vec::new(),
                }
            }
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

    /// `s'length` / `s'high` / `s'low` / `s'left` / `s'right` — fold from
    /// the object's recorded dims, the signal's shape, a record field's
    /// offset, a field/slice alias, or finally the type mark.
    fn obj_dim_attr(&mut self, bn: &str, attr: &str) -> Expr {
        // Constants/generics: the object's recorded dims (decl
        // constraint or initializer shape) fold the attribute
        // even when the type mark is unconstrained. Checked
        // before the signal path: generic names also sit in
        // the signal table carrying only their packed slot
        // width, which would fold `s'length` of a string
        // generic to 1.
        if let Some(ex) = self.obj_attr_expr(bn, attr) {
            return ex;
        }
        // Statically known for signals: arrays → element count
        // (mem depth), vectors → bit width.
        if let Some(id) = self.sig_id(bn) {
            return self.sig_dim_attr(id, attr);
        }
        // `sig.field[.field...]'length` — record field select on a
        // record-typed signal/port or record alias: the field's
        // packed width (first field = MSB).
        if let Some((b0, rest)) = bn.split_once('.') {
            if let Some(ex) = self.record_field_attr(b0, rest, attr) {
                return ex;
            }
        }
        // `alias'length` where the alias targets a field/slice
        // select with literal bounds.
        if let Some(ex) = self.alias_sel_attr(bn, attr) {
            return ex;
        }
        // Constants/generics: the object's recorded dims
        // (decl constraint or initializer shape) fold the
        // attribute even when the type mark is unconstrained.
        if let Some(ex) = self.obj_attr_expr(bn, attr) {
            return ex;
        }
        // Type marks and subtypes: `integer'high`, `my_arr'length`, ...
        self.type_attr(bn, attr)
    }

    /// `sig.field[.field...]'length` / `'high` / `'low` / `'left` / `'right`
    /// — record field select on a record-typed signal/port, record alias,
    /// or record-typed constant/generic root. `high`/`low`/`left`/`right`
    /// fold to the field's bit-window positions; `'length` folds to the
    /// element count for an array-typed field (LRM: 'length of an array is
    /// its element count — a `string(1 to 8)` field is 8, not its 64 packed
    /// bits). `None` falls through.
    fn record_field_attr(&self, b0: &str, rest: &str, attr: &str) -> Option<Expr> {
        let path: Vec<&str> = rest.split('.').collect();
        let tn = self
            .sig_id(b0)
            .and_then(|i| self.sig_rec.get(&i).cloned())
            .or_else(|| self.alias_rec.get(b0).cloned())
            .or_else(|| self.const_record_ty_of(b0))?;
        let (lsb, w) = self.record_field_offset(&tn, &path)?;
        let v = match attr {
            "length" => self.record_field_elem_count(&tn, &path).unwrap_or(w as u64),
            "high" | "left" => (lsb + w - 1) as u64,
            _ => lsb as u64, // low | right
        };
        Some(Expr::Lit(Value::from_u64(32, v)))
    }

    /// `alias'length` where the alias targets a field/slice
    /// select with literal bounds. `None` falls through.
    fn alias_sel_attr(&self, bn: &str, attr: &str) -> Option<Expr> {
        let (msb, lsb) = match self.aliases.get(&bn.to_ascii_lowercase()) {
            Some(Expr::Sel { msb, lsb, .. }) => (msb, lsb),
            _ => return None,
        };
        if let (Some(m), Some(l)) = (self.ce(msb), self.ce(lsb)) {
            if let (Some(m), Some(l)) = (m.to_u64(), l.to_u64()) {
                let v = match attr {
                    "length" => (m as i64 - l as i64).unsigned_abs() + 1,
                    "high" | "left" => m,
                    _ => l, // low | right
                };
                return Some(Expr::Lit(Value::from_u64(32, v)));
            }
        }
        None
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
                name: "$delayed".into(),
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

    /// Array attributes with an explicit dimension — `A'length(1)`,
    /// `A'high(2)` (LRM 1076 §5.2.1) arrive as Call(Attr(prefix, attr),
    /// [dim]). Fold when the dimension's bounds are statically known
    /// (signals, constants/generics with known dims, array types and
    /// subtypes); otherwise X.
    fn attr_dim_call(
        &mut self,
        kids: &[SyntaxNode],
        ap: usize,
        ak: &[SyntaxNode],
        env: &HashMap<String, Value>,
        attr_name: &str,
    ) -> Option<Expr> {
        let arg = kids
            .iter()
            .enumerate()
            .find(|(i, k)| *i != ap && is_expr_node(k.kind()))
            .map(|(_, k)| k)?;
        let dim_e = self.lower_expr(arg, env);
        let dim = self.ce(&dim_e).and_then(|v| v.to_u64()).unwrap_or(1).max(1) as usize;
        let base = ak
            .iter()
            .find(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.kw(k))
            .unwrap_or_default();
        if let Some(v) = self.attr_dim_value(&base, attr_name, dim) {
            if attr_name == "ascending" {
                return Some(Expr::Lit(Value::from_u64(1, v)));
            }
            return Some(Expr::Lit(Value::from_u64(32, v)));
        }
        Some(Expr::Lit(Value::x(if attr_name == "ascending" {
            1
        } else {
            32
        })))
    }

    // `type'val(x)` / `type'pos(x)` folds live in `attr_pos.rs`.
}
