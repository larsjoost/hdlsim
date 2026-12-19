//! VHDL dimension-attribute lowering: the `'length(n)` / `'high` / `'low`
//! / `'left` / `'right` machinery — the postfix-index element-type walk
//! (`g(k)'length(2)`), the object-recorded-dims fold, record-field and
//! alias windows, the Call(Attr) form's static fold, and the shape-bound
//! formal's runtime per-dim slot reads. Split out of `attr_expr.rs` to
//! keep the module at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// The postfix-index arm of the dimension attributes: the base carries
    /// index groups between the object name and the attribute (`g(k)'length(2)`
    /// on an array-of-arrays formal), so the attribute applies to the read's
    /// ELEMENT type. Walk the base's type one array level per index group and
    /// fold the bound from that element type's statically recorded dims.
    /// `None` keeps the object-level paths (no suffix, untyped base,
    /// unconstrained dims).
    pub(super) fn elem_dim_attr(
        &mut self,
        bn: &str,
        suffix: &[&SyntaxNode],
        attr: &str,
        dim: usize,
    ) -> Option<Expr> {
        let groups = suffix.iter().filter(|k| is_expr_node(k.kind())).count();
        if groups == 0 {
            return None;
        }
        let mut ty = match self.sig_id(bn) {
            Some(id) => self
                .sig_arr_type
                .get(&id)
                .cloned()
                .or_else(|| self.sig_type.get(&id).cloned())
                .map(|t| t.rsplit('.').next().unwrap_or("").to_ascii_lowercase()),
            None => None,
        }
        .or_else(|| {
            // A shape-bound formal records no array type: its declared
            // type mark still names the static element chain.
            self.formal_ty_name
                .get(bn)
                .map(|t| t.rsplit('.').next().unwrap_or("").to_ascii_lowercase())
        })?;
        for _ in 0..groups {
            let Some(TypeInfo::Array { elem_name, .. }) = self.types.get(&ty) else {
                return None;
            };
            ty = elem_name.clone()?;
        }
        let Some(TypeInfo::Array { dims, asc, .. }) = self.types.get(&ty).cloned() else {
            return None;
        };
        let (lo, size) = *dims.get(dim.max(1) - 1)?;
        let asc = asc.unwrap_or(false);
        let hi = lo + size as i64 - 1;
        let v = match attr {
            "length" => size as u64,
            "low" => lo.max(0) as u64,
            "high" => hi.max(0) as u64,
            "left" => {
                if asc {
                    lo.max(0) as u64
                } else {
                    hi.max(0) as u64
                }
            }
            _ => {
                if asc {
                    hi.max(0) as u64
                } else {
                    lo.max(0) as u64
                }
            } // right
        };
        Some(Expr::Lit(Value::from_u64(32, v)))
    }

    /// `s'length` / `s'high` / `s'low` / `s'left` / `s'right` — fold from
    /// the object's recorded dims, the signal's shape, a record field's
    /// offset, a field/slice alias, or finally the type mark.
    pub(super) fn obj_dim_attr(&mut self, bn: &str, attr: &str) -> Expr {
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
    pub(super) fn record_field_attr(&self, b0: &str, rest: &str, attr: &str) -> Option<Expr> {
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
    pub(super) fn alias_sel_attr(&self, bn: &str, attr: &str) -> Option<Expr> {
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

    /// A type-constraint context parses `g'length(2)` without the Attr
    /// wrapper: Call(Name, Punct('), Ident(attr), args...). The children
    /// before the attribute Ident are the postfix index groups (`g(k)'length(2)`
    /// keeps the `(k)`), the first child after it is the dimension argument.
    /// Route the array dimension attributes through the same fold as the
    /// wrapped `Call(Attr(...), [dim])` shape.
    pub(super) fn unwrapped_attr_dim_call(
        &mut self,
        kids: &[SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let np = kids.iter().position(|k| k.kind() == SyntaxKind::Name)?;
        if !kids[..np].iter().any(|k| is_expr_node(k.kind())) {
            return None;
        }
        let tick = kids.get(np + 1)?;
        if tick.kind() != SyntaxKind::Punct || self.text(tick) != "'" {
            return None;
        }
        let ap = np + 2;
        let attr_node = kids.get(ap)?;
        if attr_node.kind() != SyntaxKind::Ident {
            return None;
        }
        let attr_name = self.kw(attr_node);
        if !matches!(
            attr_name.as_str(),
            "length" | "high" | "low" | "left" | "right" | "ascending"
        ) {
            return None;
        }
        self.attr_dim_call(kids, ap, &kids[np..=ap], env, &attr_name)
    }

    /// Array attributes with an explicit dimension — `A'length(1)`,
    /// `A'high(2)` (LRM 1076 §5.2.1) arrive as Call(Attr(prefix, attr),
    /// [dim]). Fold when the dimension's bounds are statically known
    /// (signals, constants/generics with known dims, array types and
    /// subtypes); a shape-bound function formal reads the call's per-dim
    /// shape slots at runtime; otherwise X.
    pub(super) fn attr_dim_call(
        &mut self,
        kids: &[SyntaxNode],
        ap: usize,
        ak: &[SyntaxNode],
        env: &HashMap<String, Value>,
        attr_name: &str,
    ) -> Option<Expr> {
        let dim = self.attr_dim_arg(kids, ap, env);
        let (base, groups) = self.attr_dim_base_groups(ak, kids, ap);
        let groups: Vec<&SyntaxNode> = groups.iter().collect();
        if !groups.is_empty() {
            if let Some(ex) = self.elem_dim_attr(&base, &groups, attr_name, dim) {
                return Some(ex);
            }
        }
        // A shape-bound formal's dims are only known at the call: emit
        // the per-dim shape-slot read (the same slots `formal_dim_bounds`
        // uses for `m'range(2)` loop bounds) instead of folding X.
        if let Some(ex) = self.formal_dim_attr_expr(&base, attr_name, dim) {
            return Some(ex);
        }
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

    /// The explicit dimension argument of a dim attribute call
    /// (`A'length(2)`): the expr child after the Attr node, folded; a
    /// bare `A'length(1)` has none and folds to 1.
    pub(super) fn attr_dim_arg(
        &mut self,
        kids: &[SyntaxNode],
        ap: usize,
        env: &HashMap<String, Value>,
    ) -> usize {
        // `g(k)'length(2)`: the expr children BEFORE the Attr node are the
        // postfix index groups; the dim argument is the expr child AFTER it.
        let arg = kids
            .iter()
            .enumerate()
            .find(|(i, k)| *i > ap && is_expr_node(k.kind()))
            .map(|(_, k)| k);
        let dim_e = arg
            .map(|a| self.lower_expr(a, env))
            .unwrap_or_else(|| Expr::Lit(Value::from_u64(32, 1)));
        self.ce(&dim_e).and_then(|v| v.to_u64()).unwrap_or(1).max(1) as usize
    }

    /// The base object name and postfix index groups of a dim attribute
    /// (`g(k)'length(2)`): the base is a bare Name with the groups
    /// between it and the attribute Ident, or a whole postfix call whose
    /// callee Name and index groups come from the call's own children.
    /// The base object name and postfix index groups of a dim attribute
    /// (`g(k)'length(2)`): the base is a bare Name with the groups
    /// between it and the attribute Ident, or a whole postfix call whose
    /// callee Name and index groups come from the call's own children.
    /// The groups are owned clones of the base-call/attr children.
    pub(super) fn attr_dim_base_groups(
        &self,
        ak: &[SyntaxNode],
        kids: &[SyntaxNode],
        ap: usize,
    ) -> (String, Vec<SyntaxNode>) {
        let (pre, _) = kids
            .iter()
            .enumerate()
            .partition::<Vec<_>, _>(|(i, k)| *i < ap && is_expr_node(k.kind()));
        let pre_groups: Vec<&SyntaxNode> = pre.into_iter().map(|(_, k)| k).collect();
        let base_pos = ak.iter().position(|k| k.kind() == SyntaxKind::Name);
        let mut base = base_pos.map(|i| self.kw(&ak[i])).unwrap_or_default();
        if base.is_empty() {
            // The Attr's base is a whole postfix read (`g(k)'length(2)`):
            // the object name is the call's callee Name.
            if let Some(b) = ak.first().filter(|k| k.kind() == SyntaxKind::Call) {
                if let Some(n) = real_children(b)
                    .iter()
                    .find(|k| k.kind() == SyntaxKind::Name)
                {
                    base = self.kw(n);
                }
            }
        }
        // A postfix-indexed base (`g(k)'length(2)`): the attribute applies
        // to the read's ELEMENT type — walk the base's type one level per
        // index group and fold from the element type's static dims.
        let base_call_kids = match ak.first().map(|k| k.kind()) {
            Some(SyntaxKind::Call) => ak.first().map(real_children),
            _ => None,
        };
        let mut groups: Vec<SyntaxNode> = pre_groups.into_iter().cloned().collect();
        if let Some(ai) = ak.iter().rposition(|k| k.kind() == SyntaxKind::Ident) {
            match ak.first().map(|k| k.kind()) {
                Some(SyntaxKind::Name) => {
                    let inner: Vec<&SyntaxNode> = ak[1..ai].iter().collect();
                    if !inner.is_empty() {
                        groups = inner.into_iter().cloned().collect();
                    }
                }
                Some(SyntaxKind::Call) => {
                    if let Some(bk) = &base_call_kids {
                        if let Some(np) = bk.iter().position(|k| k.kind() == SyntaxKind::Name) {
                            let inner: Vec<&SyntaxNode> = bk[np + 1..]
                                .iter()
                                .filter(|k| is_expr_node(k.kind()))
                                .collect();
                            if !inner.is_empty() {
                                groups = inner.into_iter().cloned().collect();
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        (base, groups)
    }

    // `type'val(x)` / `type'pos(x)` folds live in `attr_pos.rs`.
}

impl<'a> Lower<'a> {
    /// Runtime dimension attribute on a shape-bound function formal:
    /// `m'length(2)` / `m'high(1)` inside a subprogram body reads the
    /// call's per-dim shape slots — the same slots `formal_dim_bounds`
    /// uses for `m'range(2)` loop bounds. LRM 1076 §5.2.1: the attribute
    /// takes the actual's constraint, which is only known at the call, so
    /// a static fold (the `attr_dim_value` lookup) cannot answer and
    /// folded X — corrupting every function that sizes a local from a
    /// multi-dimensional formal (e.g. `matrix'length(1)` in
    /// `conv_std_logic_vector`).
    pub(super) fn formal_dim_attr_expr(&self, base: &str, attr: &str, dim: usize) -> Option<Expr> {
        let id = self.object_id(base)?;
        let dims = self.formal_dims.get(&id)?;
        let (lo, n) = dims.get(dim.checked_sub(1)?)?;
        let lo_e = Expr::Sig(*lo);
        let n_e = Expr::Sig(*n);
        let hi_e = Expr::Bin {
            op: BinOp::Sub,
            l: Box::new(Expr::Bin {
                op: BinOp::Add,
                l: Box::new(lo_e.clone()),
                r: Box::new(n_e.clone()),
            }),
            r: Box::new(Expr::Lit(Value::from_u64(32, 1))),
        };
        match attr {
            "length" => Some(n_e),
            "low" => Some(lo_e),
            "high" => Some(hi_e),
            // The primary range keeps the actual's direction: 'left/'right
            // pick the end under a Cond on the formal's asc slot (the same
            // form `shape_slot_bound` emits). Per-dim slots (d > 1) carry
            // no direction — the multi-dim fold normalizes each dim
            // ascending, so only 'length/'low/'high fold there.
            "left" | "right" if dim == 1 => {
                let asc_slot = self.formal_dyn.get(&id).map(|&(_, a)| a)?;
                let asc = Expr::Sig(asc_slot);
                let (t, e) = if attr == "left" {
                    (lo_e, hi_e)
                } else {
                    (hi_e, lo_e)
                };
                Some(Expr::Cond {
                    c: Box::new(asc),
                    t: Box::new(t),
                    e: Box::new(e),
                })
            }
            // `ascending(d)` — no per-dim direction slot exists; the
            // formal-level fallback in `attr_dim_call` answers it.
            _ => None,
        }
    }
}
