//! VHDL expression lowering: the per-kind dispatch (`lower_expr`) plus
//! the call shape-binding trio. Each expression form lowers in a child
//! module: literals (`literal`), aggregates (`aggregate`), attributes and
//! qualified expressions (`attr_expr`), operators (`operators`), part
//! selects (`part_sel`), name resolution (`name`), calls (`call`) with
//! the fname dispatch (`dispatch`).

use super::*;

pub(super) mod aggregate;
mod attr_bounds;
mod attr_expr;
mod attr_pos;
mod call;
pub(in crate::vhdl_lower) mod call_args;
mod call_marks;
mod convert;
mod dispatch;
mod literal;
mod name;
mod operators;
mod part_sel;

/// A record-field select actual's shape bind: (low index, ascending, dims).
type FieldShape = (Expr, Expr, Vec<(Expr, Expr)>);

impl<'a> Lower<'a> {
    pub(super) fn lower_expr(&mut self, e: &SyntaxNode, env: &HashMap<String, Value>) -> Expr {
        match e.kind() {
            SyntaxKind::Literal => self.lower_literal(e, env),
            SyntaxKind::ParenExpr => {
                let inner = real_children(e)
                    .into_iter()
                    .find(|k| is_expr_node(k.kind()));
                match inner {
                    Some(k) => self.lower_expr(&k, env),
                    None => Expr::Lit(Value::x(1)),
                }
            }
            SyntaxKind::Qualified => self.lower_qualified(e, env),
            // VHDL-2008 conditional expression `v when c else e` (children:
            // value, condition, else) or the `??` operator (children: value,
            // condition).
            SyntaxKind::CondExpr => {
                let kids: Vec<SyntaxNode> = real_children(e)
                    .into_iter()
                    .filter(|k| is_expr_node(k.kind()))
                    .collect();
                match kids.as_slice() {
                    [v, c, el] => Expr::Cond {
                        c: Box::new(self.lower_expr(c, env)),
                        t: Box::new(self.lower_expr(v, env)),
                        e: Box::new(self.lower_expr(el, env)),
                    },
                    [v, c] => Expr::Cond {
                        c: Box::new(self.lower_expr(c, env)),
                        t: Box::new(self.lower_expr(v, env)),
                        e: Box::new(Expr::Lit(Value::x(32))),
                    },
                    _ => Expr::Lit(Value::x(32)),
                }
            }
            SyntaxKind::Name => self.lower_name(e, env),
            SyntaxKind::BinExpr => self.lower_bin_expr(e, env),
            SyntaxKind::UnaryExpr => self.lower_unary_expr(e, env),
            SyntaxKind::Call => self.lower_call(e, env),
            SyntaxKind::PartSelect => self.lower_part_select(e, env),
            SyntaxKind::Attr => self.lower_attr(e),
            SyntaxKind::Aggregate => {
                let w = self.agg_target_w.unwrap_or(32);
                self.lower_aggregate(e, env, w)
            }
            // VHDL-2008 external name in expression position
            // (`q <= << signal dut.s : std_logic >>;`): the hierarchical
            // target is not simulated — placeholder, no diagnostic.
            SyntaxKind::ExtName => Expr::Lit(Value::x(1)),
            _ => {
                self.err(e.span(), format!("unsupported expression {:?}", e.kind()));
                Expr::Lit(Value::x(1))
            }
        }
    }

    /// A call's shape binds: for every formal position that is shape-bound
    /// in any same-name candidate, resolve the actual's index range in the
    /// caller's context (see `actual_shape` for the per-actual cases).
    /// Positions with an unresolvable actual omit the bind.
    pub(super) fn call_shape_binds(
        &self,
        fname: &str,
        args: &[Expr],
        nodes: &[SyntaxNode],
    ) -> Vec<ShapeBind> {
        let owned: Vec<Option<SyntaxNode>> = nodes.iter().cloned().map(Some).collect();
        self.call_shape_binds_opt(fname, args, &owned)
    }

    /// [`Self::call_shape_binds`] over per-formal argument nodes where a
    /// default-filled gap carries `None` (named-association reordering,
    /// see `call_args.rs`): the gap omits its bind and the callee falls
    /// back to its recorded convention.
    pub(super) fn call_shape_binds_opt(
        &self,
        fname: &str,
        args: &[Expr],
        nodes: &[Option<SyntaxNode>],
    ) -> Vec<ShapeBind> {
        // `fname` may already be a resolved unit-qualified key; the scope
        // chain falls through to the bare package-merged entries.
        let Some((_, cands)) = self.func_cands(fname) else {
            return Vec::new();
        };
        let max_args = cands.iter().map(|f| f.args.len()).max().unwrap_or(0);
        let positions: Vec<usize> = (0..max_args).collect();
        let mut binds = Vec::new();
        for p in positions {
            let Some(a) = args.get(p) else {
                continue;
            };
            let node = nodes.get(p).and_then(|n| n.as_ref());
            // A type-conversion actual (`std_ulogic_vector(y)`) dispatches
            // on the conversion's target mark (LRM 8.6): the lowering
            // passes the operand through bit-identically, so the walked
            // object mark below answers the operand's type (`unsigned` for
            // `y : unsigned`) and the runtime type filter drops the
            // conversion-typed overload — `conv_float(std_ulogic_vector(y))`
            // bound the treat-as-integer `conv_float(unsigned)` overload and
            // returned the raw bit-pattern integer.
            let conv = self.conversion_type_mark(node);
            let ty = if conv.is_empty() {
                self.actual_type_mark(a)
            } else {
                conv
            };
            let shape = self.actual_shape(a, node);
            if let Some((mut lo, mut asc)) = shape {
                let mut dims = self.actual_dims(a, node);
                // A record-field select actual binds the FIELD's own index
                // convention: the select's bounds are bit offsets in the packed
                // record, not index bounds (see `sel_field_shape`).
                if let Some((flo, fasc, fdims)) = self.sel_field_shape(a) {
                    lo = flo;
                    asc = fasc;
                    dims = fdims;
                }
                // A concat/literal actual's LRM low index follows the formal's
                // recorded convention: a string formal indexes 1-based
                // ("abc" has range 1 to 3), every other array formal 0-based.
                // The generic (0, ascending) bind shifted all string-formal
                // addressing one element down (`head4`'s `arg(1 to 4)` of
                // "abcdef" read "bcde").
                if matches!(a, Expr::Concat(_) | Expr::Lit(_)) {
                    self.rebind_concat_lo(cands, p, &mut lo, &mut dims);
                }
                binds.push(ShapeBind {
                    formal: p,
                    lo,
                    asc,
                    dims,
                    ty,
                });
            } else if !ty.is_empty() {
                // No shape to bind, but the actual carries a type mark:
                // emit a type-only bind so the runtime type filter can
                // distinguish same-width overloads by formal type mark
                // (LRM 12.5.2 per-formal matching).
                binds.push(ShapeBind {
                    formal: p,
                    lo: Expr::Lit(Value::from_u64(32, 0)),
                    asc: Expr::Lit(Value::from_u64(32, 1)),
                    dims: Vec::new(),
                    ty,
                });
            }
        }
        binds
    }

    /// The concat/literal actual's form-low bind: the formal's recorded
    /// low index overrides the generic (0, ascending) default.
    fn rebind_concat_lo(
        &self,
        cands: &[FuncIr],
        formal: usize,
        lo: &mut Expr,
        dims: &mut [(Expr, Expr)],
    ) {
        let fb = cands
            .iter()
            .flat_map(|f| f.hidden.iter())
            .filter(|h| h.formal == formal)
            .map(|h| h.fb_lo)
            .max()
            .unwrap_or(0);
        if let Expr::Lit(v) = lo {
            *v = Value::from_u64(32, fb.max(0) as u64);
        }
        if let Some(d0) = dims.first_mut() {
            d0.0 = lo.clone();
        }
    }

    /// The actual's per-dimension (low, size) for the callee's
    /// multi-dimensional fold, in the caller's context: a signal actual's
    /// recorded `sig_dims`; a folded constant's `obj_dims`; a concat or
    /// literal actual's single static dimension from the bit width (see
    /// `actual_shape` for why the element order is the descending
    /// convention). Empty when the shape is not statically known — the
    /// callee falls back to its recorded convention per dimension.
    fn actual_dims(&self, a: &Expr, node: Option<&SyntaxNode>) -> Vec<(Expr, Expr)> {
        let dims = match a {
            Expr::Sig(s) => self.sig_dims.get(s).cloned(),
            // A slice actual `s(msb downto lsb)` carries the slice's own
            // bounds: dim = (lsb, msb - lsb + 1).
            Expr::Sel { msb, lsb, .. } => {
                let m = self.ce(msb).and_then(|v| v.to_u64()).unwrap_or(0);
                let l = self.ce(lsb).and_then(|v| v.to_u64()).unwrap_or(0);
                Some(vec![(
                    l as i64,
                    (m.max(l) - l.min(m))
                        .saturating_add(1)
                        .min(super::est_width::MAX_EST_WIDTH as u64) as usize,
                )])
            }
            Expr::Concat(_) | Expr::Lit(_) => {
                let n = self.expr_width_est(a).max(1);
                Some(vec![(0, n)])
            }
            _ => {
                let key = self.obj_name(node);
                self.obj_dims.get(&key).cloned()
            }
        };
        dims.unwrap_or_default()
            .into_iter()
            .map(|(lo, n)| {
                (
                    Expr::Lit(Value::from_u64(32, lo.max(0) as u64)),
                    Expr::Lit(Value::from_u64(32, n.max(1) as u64)),
                )
            })
            .collect()
    }

    /// The actual's declared type mark for dispatch hints: the root
    /// object's recorded mark (`sig_type`), looked through the
    /// bit-identical wrappers (`Signed`, resizes, slices, element reads).
    /// Empty when the actual carries no recorded object — constants,
    /// operators, function results.
    fn actual_type_mark(&self, a: &Expr) -> String {
        let mut cur = a;
        loop {
            match cur {
                Expr::Sig(s) => {
                    return self.sig_type.get(s).cloned().unwrap_or_default();
                }
                Expr::Signed(e) | Expr::Resize { e, .. } | Expr::Idx { e, .. } => cur = e,
                Expr::Sel { .. } => return self.sel_chain_type_mark(cur),
                _ => return String::new(),
            }
        }
    }

    /// Type mark of a select chain rooted at a record / array-of-record
    /// object: a select CHANGES the type (a record field's mark is the
    /// field's own, an array element's the element's). Walking through to
    /// the root returned the root's mark, so a
    /// `conv_normalized(data.re, ...)` actual carried `complex` instead of
    /// `real` and the runtime type filter re-picked the complex overload
    /// at every nesting level — mutual recursion between the overloads.
    /// Falls back to the root's mark (the pre-fix behavior, correct for
    /// slices of vectors) when the select cannot be resolved statically.
    fn sel_chain_type_mark(&self, e: &Expr) -> String {
        // Unwind the Sel chain to the root, then resolve root-outward.
        let mut sels: Vec<(&Expr, &Expr)> = Vec::new();
        let mut cur = e;
        let root = loop {
            match cur {
                Expr::Sel { e, msb, lsb } => {
                    sels.push((msb.as_ref(), lsb.as_ref()));
                    cur = e;
                }
                Expr::Sig(s) => break *s,
                _ => return String::new(),
            }
        };
        // The root's record mark: formals via `map_slot_records`, signals
        // via the same machinery. An array-of-records root's first select
        // indexes the array (element mark); only deeper selects address
        // the element's fields.
        let elem_array = self.sig_elem_rec.get(&root).cloned();
        let mut cur_mark = match self.sig_rec.get(&root).cloned() {
            Some(m) => m,
            None => match elem_array.clone() {
                Some(en) => en,
                None => return self.sig_type.get(&root).cloned().unwrap_or_default(),
            },
        };
        for (i, (msb, lsb)) in sels.iter().enumerate() {
            if i == 0 && elem_array.is_some() {
                continue;
            }
            match self.types.get(&cur_mark) {
                Some(TypeInfo::Record { .. }) => {
                    let (Expr::Lit(m), Expr::Lit(l)) = (msb, lsb) else {
                        // Dynamic bounds inside a record: the select is not
                        // statically a field — no mark hint (width rules
                        // decide, the pre-shape-bind behavior).
                        return String::new();
                    };
                    let (Some(m), Some(l)) = (m.to_u64(), l.to_u64()) else {
                        return String::new();
                    };
                    match self.record_field_ty_at_offset(&cur_mark, l, m) {
                        Some(t) => cur_mark = t,
                        None => return String::new(),
                    }
                }
                Some(TypeInfo::Array {
                    elem_name: Some(en),
                    ..
                }) => cur_mark = en.clone(),
                _ => return String::new(),
            }
        }
        cur_mark
    }

    /// Shape of a record-FIELD select actual (`data.a`): the select's
    /// bounds are bit offsets in the packed record, not index bounds, so
    /// the slice arm of `actual_shape` reports the field's bit offset as
    /// the low index — `data.a` of an 8-bit field at offset 8 bound as
    /// range 8 to 15, and every `data(i)` read in the callee fell outside
    /// the formal and returned 0. A pure field-select chain (root is a
    /// plain record, every select resolves a record field) carries the
    /// field type's own index convention instead: the resolved mark's
    /// array dims. Genuine vector slices (`v(15 downto 8)`, whose lsb IS
    /// an index bound) and array-of-records roots keep the slice behavior.
    fn sel_field_shape(&self, a: &Expr) -> Option<FieldShape> {
        if !matches!(a, Expr::Sel { .. }) {
            return None;
        }
        // Unwind the Sel chain to the root (outermost select first).
        let mut sels: Vec<(&Expr, &Expr)> = Vec::new();
        let mut cur = a;
        let root = loop {
            match cur {
                Expr::Sel { e, msb, lsb } => {
                    sels.push((msb.as_ref(), lsb.as_ref()));
                    cur = e;
                }
                Expr::Sig(s) => break *s,
                _ => return None,
            }
        };
        // Only a plain record root makes every select a field select; an
        // array-of-records root's first select is an array index.
        let mut cur_mark = self.sig_rec.get(&root)?.clone();
        for (msb, lsb) in &sels {
            if !matches!(self.types.get(&cur_mark), Some(TypeInfo::Record { .. })) {
                return None;
            }
            let (Expr::Lit(m), Expr::Lit(l)) = (*msb, *lsb) else {
                return None;
            };
            let (Some(m), Some(l)) = (m.to_u64(), l.to_u64()) else {
                return None;
            };
            cur_mark = self.record_field_ty_at_offset(&cur_mark, l, m)?;
        }
        // The field type's own index convention: array types carry their
        // dims on the TypeInfo, vector subtypes (`vec_t is
        // std_ulogic_vector(7 downto 0)`) in the type-level maps.
        let (dims, asc) = match self.types.get(&cur_mark) {
            Some(TypeInfo::Array { dims, asc, .. }) => (dims.clone(), asc.unwrap_or(false)),
            _ => {
                let d = self.type_dims.get(&cur_mark)?;
                (
                    d.clone(),
                    self.type_asc.get(&cur_mark).copied().unwrap_or(false),
                )
            }
        };
        let &(lo, _) = dims.first()?;
        let lit = |v: u64| Expr::Lit(Value::from_u64(32, v));
        let dims_e = dims
            .iter()
            .map(|&(lo, n)| (lit(lo.max(0) as u64), lit(n.max(1) as u64)))
            .collect();
        Some((lit(lo.max(0) as u64), lit(asc as u64), dims_e))
    }

    /// A type-conversion argument's target mark (`std_ulogic_vector(y)`):
    /// the argument node parses as a Call whose callee is a type mark with
    /// exactly one argument. Restricted to the built-in vector conversions
    /// the lowering passes through bit-identically (`type_convert_call`) —
    /// user-type conversions keep the walked mark, which stays correct for
    /// subtype marks the formal's declared type already matches. Empty when
    /// the node is not a vector conversion.
    fn conversion_type_mark(&self, node: Option<&SyntaxNode>) -> String {
        let Some(n) = node else {
            return String::new();
        };
        if n.kind() != SyntaxKind::Call {
            return String::new();
        }
        let kids = real_children(n);
        let name = kids
            .iter()
            .find(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k))
            .unwrap_or_default();
        let fname = name
            .rsplit('.')
            .next()
            .unwrap_or(name.as_str())
            .to_ascii_lowercase();
        // Argument count excludes the callee Name itself (it is an
        // expression child in the CST: `f(x)` is Call[Name f, Name x]).
        let nargs = match kids.iter().position(|k| k.kind() == SyntaxKind::Name) {
            Some(p) => kids[p + 1..]
                .iter()
                .filter(|k| is_expr_node(k.kind()))
                .count(),
            None => 0,
        };
        if nargs == 1
            && matches!(
                fname.as_str(),
                "std_logic_vector" | "std_ulogic_vector" | "unsigned" | "signed" | "bit_vector"
            )
        {
            return fname;
        }
        String::new()
    }

    /// One actual's index range in the caller's context, best-effort: an
    /// outer shape-bound formal chains its own hidden slots; a recorded
    /// shape (`sig_asc`) lowers to literals; a folded constant actual
    /// carries no id, so its declared range comes from the recorded object
    /// shape (`obj_dims`/`obj_asc`) under the actual's name; a constrained
    /// formal actual keeps its raw (0, descending) convention; a concat or
    /// literal actual packs its elements MSB-end (the first source element
    /// at the highest bit), so its (0, descending) shape is statically
    /// known from the width. `None` omits the bind — the callee falls back
    /// to its recorded convention, which is the pre-shape-binding behavior
    /// bit for bit.
    fn actual_shape(&self, a: &Expr, node: Option<&SyntaxNode>) -> Option<(Expr, Expr)> {
        match a {
            Expr::Sig(s) => {
                if let Some(&(flo, fasc)) = self.formal_dyn.get(s) {
                    return Some((Expr::Sig(flo), Expr::Sig(fasc)));
                }
                if let Some(&(lo, asc)) = self.sig_asc.get(s) {
                    return Some((
                        Expr::Lit(Value::from_u64(32, lo.max(0) as u64)),
                        Expr::Lit(Value::from_u64(32, asc as u64)),
                    ));
                }
                // A constrained formal actual (subtype-typed, no constraint
                // node): its addressing convention is the raw (0, descending).
                self.fn_formals.contains(s).then(|| {
                    (
                        Expr::Lit(Value::from_u64(32, 0)),
                        Expr::Lit(Value::from_u64(32, 0)),
                    )
                })
            }
            // Concat / literal: the element order is statically known, no
            // recorded object needed — the (0, ascending) bind matches the
            // recorded ascending-signal convention the callee addresses
            // with (omitting the bind left `'range` loops empty and fixed
            // offsets raw low-aligned, so a
            // `to_bitvector(std_ulogic_vector'(a & b))` actual returned X).
            // A named constant folds to a literal but keeps its declared
            // shape via `const_actual_shape` — see objects.rs.
            Expr::Concat(_) | Expr::Lit(_) => {
                Some(self.const_actual_shape(node).unwrap_or_else(|| {
                    (
                        Expr::Lit(Value::from_u64(32, 0)),
                        Expr::Lit(Value::from_u64(32, 1)),
                    )
                }))
            }
            // A slice actual's index range is its own window: the low bound
            // is the slice's lsb and the direction follows the prefix's
            // convention. See `slice_actual_shape`.
            Expr::Sel { e, lsb, .. } => {
                let Expr::Sig(s) = &**e else {
                    return None;
                };
                self.slice_actual_shape(*s, lsb)
            }
            // Folded constant: the recorded object shape under the actual's
            // name.
            _ => {
                let key = self.obj_name(node);
                let &(lo, _) = self.obj_dims.get(&key).and_then(|d| d.first())?;
                let asc = self
                    .obj_asc
                    .get(&key)
                    .and_then(|d| d.first().copied())
                    .unwrap_or(false);
                Some((
                    Expr::Lit(Value::from_u64(32, lo.max(0) as u64)),
                    Expr::Lit(Value::from_u64(32, asc as u64)),
                ))
            }
        }
    }

    /// Slice arm of [`Self::actual_shape`]: the actual's index range is its
    /// own window — the low bound is the slice's lsb and the direction
    /// follows the prefix's convention (the LRM requires the slice's
    /// direction to match its prefix). Without this arm the bind was
    /// omitted entirely and the callee's shape slots stayed unfilled — the
    /// runtime overload picker then had no shape/type information and a
    /// width-exact integer formal hijacked a std_ulogic_vector slice
    /// actual (`conv_float(w(0 to 31))` read the f32 bits as a signed
    /// integer: the complex_* census family).
    fn slice_actual_shape(&self, s: SigId, lsb: &Expr) -> Option<(Expr, Expr)> {
        if let Some(&(_, fasc)) = self.formal_dyn.get(&s) {
            return Some((lsb.clone(), Expr::Sig(fasc)));
        }
        let asc = if let Some(&(_, a)) = self.sig_asc.get(&s) {
            a
        } else if self.fn_formals.contains(&s) {
            // A constrained formal actual's slice: the raw (0, descending)
            // convention, same as the bare signal arm.
            false
        } else {
            return None;
        };
        Some((lsb.clone(), Expr::Lit(Value::from_u64(32, asc as u64))))
    }

    /// The recorded-shape lookup key of an actual node: the node's full
    /// (lowercased) text, falling back to its last dotted segment —
    /// `obj_dims`/`obj_asc` are keyed by bare object name.
    pub(super) fn obj_name(&self, n: Option<&SyntaxNode>) -> String {
        let Some(n) = n else {
            return String::new();
        };
        let t = self.text(n).to_ascii_lowercase();
        match t.rsplit_once('.') {
            Some((_, last)) => last.to_string(),
            None => t,
        }
    }

    /// Thin dispatcher for [`Self::typed_record_aggregate`] (defined in the
    /// `aggregate` child module); keeps the `pub(super)` call sites in
    /// `decls.rs` unchanged.
    pub(super) fn lower_typed_record_aggregate(
        &mut self,
        e: &SyntaxNode,
        tn: &str,
        fields: &[(String, usize, usize)],
        env: &HashMap<String, Value>,
    ) -> Expr {
        self.typed_record_aggregate(e, tn, fields, env)
    }

    /// Thin dispatcher for [`Self::array_aggregate_specs`] (defined in the
    /// `aggregate` child module); keeps the `pub(super)` call sites in
    /// `decls.rs` and `aggregate.rs` unchanged.
    pub(super) fn lower_array_aggregate_specs(
        &mut self,
        e: &SyntaxNode,
        n: usize,
        elem: usize,
        elem_name: Option<String>,
        rng: super::expr::aggregate::AggRange,
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        self.array_aggregate_specs(e, n, elem, elem_name, rng, env)
    }
}
