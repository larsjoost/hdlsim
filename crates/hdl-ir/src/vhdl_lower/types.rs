//! Type-declaration lowering: user types and subtypes, physical units and literals, view declarations, builtin-type registration, and resolve_type.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

mod array;
mod builtin;
mod decl;
mod phys;

use super::*;

impl<'a> Lower<'a> {
    /// `attribute name : type;` — register the attribute name as user-defined
    /// so `x'name` lowers to X without a warning. Returns the name.
    pub(super) fn register_attr_decl(&mut self, d: &SyntaxNode) -> Option<String> {
        let name = real_children(d)
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .find(|w| w != "attribute")?;
        self.attr_decls.insert(name.clone());
        Some(name)
    }

    /// Resolve a type mark + optional constraint to (width, signed, mem_depth).
    /// Type mark of an interface element, given the children after the `:`:
    /// the first Name, skipping a VHDL-2019 `view [(] ViewName [)] of` prefix.
    pub(super) fn iface_type_mark<'k>(&self, after: &'k [SyntaxNode]) -> Option<&'k SyntaxNode> {
        let is_view = after
            .first()
            .is_some_and(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "view");
        if is_view {
            let of = after
                .iter()
                .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "of")?;
            after[of + 1..]
                .iter()
                .find(|k| k.kind() == SyntaxKind::Name)
        } else {
            after.iter().find(|k| k.kind() == SyntaxKind::Name)
        }
    }

    /// VHDL-2019 view declaration: register the view name as an alias of its
    /// subtype's type, so `port (bus : view V of T)` elements and `V'converse`
    /// aliases resolve to `T`.
    pub(super) fn lower_view_decl(&mut self, d: &SyntaxNode) {
        let kids = real_children(d);
        let Some(name_node) = kids.iter().find(|k| k.kind() == SyntaxKind::Name) else {
            return;
        };
        let name = self.kw(name_node);
        let of_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "of");
        let tm = of_pos.and_then(|p| kids[p + 1..].iter().find(|k| k.kind() == SyntaxKind::Name));
        let ti = match tm {
            Some(tm) => {
                let tname = self.kw(tm);
                self.types
                    .get(&tname)
                    .cloned()
                    .or_else(|| {
                        let last = tname.split('.').next_back().unwrap_or(tname.as_str());
                        self.types.get(last).cloned()
                    })
                    .unwrap_or(TypeInfo::Scalar)
            }
            None => TypeInfo::Scalar,
        };
        self.types.insert(name.clone(), ti);
    }

    pub(super) fn resolve_type(
        &mut self,
        mark: &SyntaxNode,
        constraint: Option<&SyntaxNode>,
        span: Span,
    ) -> (usize, bool, Option<usize>, bool) {
        let name = self.kw(mark);
        let Some(base) = self.resolve_type_base(&name) else {
            return self.resolve_unknown_mark(&name, span);
        };
        match base {
            TypeInfo::Vector { signed } => {
                // An unconstrained `line` (std.textio) is a string buffer of
                // up to TEXTIO_LINE_CAP bytes.
                if name == "line" && constraint.is_none() {
                    return (TEXTIO_LINE_CAP * 8, signed, None, false);
                }
                let w = constraint
                    .map(|c| self.constraint_width(c))
                    .unwrap_or_else(|| self.type_widths.get(&name).copied().unwrap_or(1))
                    .max(1);
                // Strings pack 8 bits per character (like string literals).
                let w = if name == "string" { w * 8 } else { w };
                (w, signed, None, false)
            }
            TypeInfo::Integer { signed } => (32, signed, None, false),
            TypeInfo::Physical => (64, false, None, false),
            TypeInfo::Real => (64, false, None, true),
            TypeInfo::Scalar => (1, false, None, false),
            TypeInfo::Char => (8, false, None, false),
            TypeInfo::Enum(ref lits) => {
                let w = bits_for(lits.len());
                (w, false, None, false)
            }
            TypeInfo::Array {
                elem,
                depth,
                dims,
                elem_name,
                ..
            } => self.resolve_array_mark(elem, depth, &dims, elem_name.as_deref(), constraint),
            TypeInfo::Record { fields, .. } => {
                let mut widths: Vec<usize> = fields.iter().map(|f| f.1).collect();
                if let Some(c) = constraint {
                    self.apply_record_constraint_widths(c, &mut widths);
                }
                (widths.iter().sum::<usize>().max(1), false, None, false)
            }
            TypeInfo::Handle => (64, false, None, false),
        }
    }

    /// Override record field widths from a subtype constraint's PartSelect
    /// children (`t_rec(f(31 downto 0))`): match by position against the
    /// field width list (the constraint lists fields in declaration order).
    fn apply_record_constraint_widths(&mut self, constraint: &SyntaxNode, widths: &mut [usize]) {
        let kids = real_children(constraint);
        let mut fi = 0;
        for k in &kids {
            if k.kind() != SyntaxKind::Range {
                continue;
            }
            let ps = real_children(k)
                .into_iter()
                .find(|c| c.kind() == SyntaxKind::PartSelect);
            let Some(ps) = ps else { continue };
            let ps_kids = real_children(&ps);
            let empty = HashMap::new();
            let exprs: Vec<Expr> = ps_kids
                .iter()
                .filter(|c| c.kind() == SyntaxKind::Literal)
                .map(|c| self.lower_expr(c, &empty))
                .collect();
            let lits: Vec<i64> = exprs
                .iter()
                .filter_map(|e| self.ce_env(e, &empty).and_then(|v| v.to_i64()))
                .collect();
            if lits.len() >= 2 && fi < widths.len() {
                let descending = ps_kids
                    .iter()
                    .any(|c| c.kind() == SyntaxKind::Ident && self.kw(c) == "downto");
                let (a, b) = (lits[0], lits[1]);
                let (low, high) = if descending { (b, a) } else { (a, b) };
                if high >= low {
                    widths[fi] = (high - low + 1) as usize;
                }
            }
            fi += 1;
        }
    }

    /// TypeInfo of a type mark, with a SELECTED mark (`work.p.t`) resolved
    /// in its own package FIRST: packages can export the same type name,
    /// and the bare-keyed map's last import wins, so bare-key resolution
    /// alone can bind another package's same-named type (an array of
    /// 64-bit vector records vs an array of 128-bit real records, say).
    pub(super) fn type_mark_info(&self, tn: &str) -> Option<TypeInfo> {
        if tn.contains('.') {
            let parts: Vec<&str> = tn.split('.').collect();
            if parts.len() >= 2 {
                let last = parts[parts.len() - 1];
                if let Some(p) = self.pkgs.get(parts[parts.len() - 2]) {
                    if let Some((_, v)) = p.types.iter().find(|(k, _)| k == last) {
                        return Some(v.clone());
                    }
                }
            }
        }
        self.types.get(tn).cloned().or_else(|| {
            let bare = tn.rsplit('.').next().unwrap_or(tn);
            self.types.get(bare).cloned()
        })
    }

    /// TypeInfo of a type mark: the registered name, or for a selected mark
    /// `lib.pkg.type` (e.g. ieee.numeric_std.unsigned) the package item,
    /// falling back to the bare item name (builtin/std types like `unsigned`
    /// are pre-registered and thus not re-exported by the package).
    pub(super) fn resolve_type_base(&self, name: &str) -> Option<TypeInfo> {
        self.types.get(name).cloned().or_else(|| {
            let parts: Vec<&str> = name.split('.').collect();
            if parts.len() < 2 {
                return None;
            }
            let last = parts[parts.len() - 1];
            if let Some(p) = self.pkgs.get(parts[parts.len() - 2]) {
                if let Some((_, v)) = p.types.iter().find(|(k, _)| k == last) {
                    return Some(v.clone());
                }
            }
            self.types.get(last).cloned()
        })
    }

    /// A type mark that names no registered type: a signal/port
    /// (`X'subtype`) adopts the object's width as an anonymous vector; a
    /// dotted `obj.field[.field...]` mark (`AxiBus.WriteAddress'subtype`)
    /// adopts the field's width — a record-typed field yields the record's
    /// total width, and `as_record` on the same dotted name gives the record
    /// type for member selects on the declared object; anything else is
    /// E0401.
    fn resolve_unknown_mark(
        &mut self,
        name: &str,
        span: Span,
    ) -> (usize, bool, Option<usize>, bool) {
        if let Some(id) = self.sig_id(name) {
            let w = self.sig_width.get(&id).copied().unwrap_or(1).max(1);
            return (w, false, None, false);
        }
        if let Some((b, rest)) = name.split_once('.') {
            let path: Vec<&str> = rest.split('.').collect();
            let tn = self
                .sig_id(b)
                .and_then(|i| self.sig_rec.get(&i).cloned())
                .or_else(|| self.alias_rec.get(b).cloned());
            if let Some(tn) = tn {
                if let Some((_, w)) = self.record_field_offset(&tn, &path) {
                    return (w.max(1), false, None, false);
                }
            }
        }
        if self.suppress_err == 0 {
            self.diags.push(Diagnostic {
                code: "E0401",
                severity: Severity::Error,
                span: Some(span),
                message: format!("unknown type '{}'", name),
                help: Some(
                    "known type marks: bit, boolean, character, integer, natural, positive, \
                     real, time, string, bit_vector, std_logic, std_ulogic, std_logic_vector, \
                     std_ulogic_vector, unsigned, signed \
                     (std.standard / ieee.std_logic_1164 / ieee.numeric_std)"
                        .to_string(),
                ),
            });
        }
        (1, false, None, false)
    }

    /// Width/depth of an array type mark. A constrained mark (`array
    /// (field_id) of field_t`) covers every element of its own dims: the
    /// flat width is elem × ∏ sizes, not the bare element width — otherwise
    /// objects of the type collapse to one element and named-choice/OTHERS
    /// aggregates cannot re-size them. Unconstrained marks (empty dims) keep
    /// the element width; the object's own constraint sizes those.
    fn resolve_array_mark(
        &mut self,
        elem: usize,
        depth: usize,
        dims: &[(i64, usize)],
        elem_name: Option<&str>,
        constraint: Option<&SyntaxNode>,
    ) -> (usize, bool, Option<usize>, bool) {
        let w = if dims.is_empty() {
            elem
        } else {
            elem.max(1) * dims.iter().map(|(_, n)| (*n).max(1)).product::<usize>()
        };
        // An unconstrained array type mark with an object index
        // constraint (`arr : rem_n_array_t(0 to 7)` of 1-bit
        // vectors) sizes the memory depth from that constraint —
        // the declared depth is the placeholder 1, and leaving it
        // collapses every element onto row 0 (whole-array assigns
        // then compare equal every sweep and the object freezes).
        let depth = if dims.is_empty() {
            constraint
                .map(|c| {
                    // Best-effort depth estimate: `resolve_type`
                    // re-runs in contexts where the constraint's
                    // bound names are not in scope (protected-body
                    // shared variables re-resolved outside their
                    // body context), and the estimate must not
                    // report spurious E0401s there — unresolvable
                    // bounds fall back to the declared depth, like
                    // the width estimator.
                    self.suppress_err += 1;
                    let n = self.constraint_width(c);
                    self.suppress_err -= 1;
                    n
                })
                .filter(|n| *n > 1)
                .unwrap_or(depth)
        } else {
            depth
        };
        // An array whose ELEMENT type is real carries real element
        // semantics: the object registers as SigKind::Real so indexed
        // reads (`arr(i)`) decode f64, and whole-object arithmetic keeps
        // IEEE-754 behavior. Without it every element read is an integer
        // bit pattern (LOG's LOGF_HEAD tables read 2.2e18 for ln(2) and
        // every downstream real computation diverged).
        let real = elem_name
            .and_then(|en| self.types.get(en))
            .map(|t| matches!(t, TypeInfo::Real))
            .unwrap_or(false);
        (w, false, Some(depth), real)
    }
}

/// Resolved multi-group object shape: the innermost element width (one
/// memory word per element), the total memory depth (∏ group sizes), and
/// the per-group `(low, size)` dims for index linearization.
pub(super) struct MultiDimObject {
    pub elem_w: usize,
    pub mem: usize,
    pub dims: Vec<(i64, usize)>,
}

impl<'a> Lower<'a> {
    /// Resolve a multi-group index constraint on an array-of-unconstrained-
    /// array type mark (`signal m : mat_t(0 TO 2)(0 TO 1)`): each sibling
    /// Range group constrains one level of the element-type chain, so the
    /// object stores one word per innermost element.
    pub(super) fn resolve_multidim_object(
        &mut self,
        mark: &SyntaxNode,
        groups: &[SyntaxNode],
    ) -> Option<MultiDimObject> {
        let tn = self.kw(mark).to_ascii_lowercase();
        let Some(TypeInfo::Array {
            elem_name: Some(_),
            dims,
            ..
        }) = self.resolve_type_base(&tn)
        else {
            return None;
        };
        // A constrained type mark carries its own index; sibling groups
        // would over-constrain it.
        if !dims.is_empty() {
            return None;
        }
        let mut cur_ty = tn;
        let mut all_dims = Vec::new();
        for g in groups {
            let Some(TypeInfo::Array { elem_name, .. }) = self.types.get(&cur_ty).cloned() else {
                return None;
            };
            let gd = self.constraint_dims(g);
            if gd.is_empty() {
                return None;
            }
            all_dims.extend(gd);
            let en = elem_name?;
            cur_ty = en.to_ascii_lowercase();
        }
        // Every group consumed: the innermost element must be fully
        // constrained (scalar/record, or an array with its own dims).
        let elem_w = match self.types.get(&cur_ty) {
            Some(TypeInfo::Array { elem, dims, .. }) if !dims.is_empty() => (*elem).max(1),
            Some(TypeInfo::Record { fields, .. }) => {
                fields.iter().map(|f| f.1).sum::<usize>().max(1)
            }
            Some(TypeInfo::Real) => 64,
            Some(TypeInfo::Integer { .. }) => 32,
            Some(TypeInfo::Enum(lits)) => bits_for(lits.len()),
            _ => return None,
        };
        let mem: usize = all_dims.iter().map(|d| d.1.max(1)).product();
        Some(MultiDimObject {
            elem_w,
            mem,
            dims: all_dims,
        })
    }

    pub(super) fn lower_subtype_decl(&mut self, d: &SyntaxNode) {
        let kids = real_children(d);
        // kids[0] is the `subtype` keyword; the name is the next ident.
        let name = kids
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Ident)
            .nth(1)
            .map(|k| self.kw(k));
        let Some(name) = name else { return };
        // `subtype s is base [(constraint)] [range ...]`
        let is_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "is");
        let Some(is_pos) = is_pos else { return };
        // `subtype s is res_fn base` — a resolved subtype: two name-like
        // tokens after `is` before any constraint, the first an Ident (the
        // resolution function) and the second a Name (the base type mark).
        // `subtype s is base range …` has one (`range` is an Ident but not
        // followed by a Name as a direct sibling pair).
        let mut toks: Vec<&SyntaxNode> = Vec::new();
        for k in &kids[is_pos + 1..] {
            if k.kind() == SyntaxKind::Range
                || (k.kind() == SyntaxKind::Ident && self.kw(k) == "range")
            {
                break;
            }
            if matches!(k.kind(), SyntaxKind::Ident | SyntaxKind::Name) {
                toks.push(k);
            }
        }
        if toks.len() >= 2 && toks[1].kind() == SyntaxKind::Name {
            self.subtype_resfn
                .insert(name.to_ascii_lowercase(), self.kw(toks[0]));
        }
        let base = toks.iter().find(|k| k.kind() == SyntaxKind::Name).cloned();
        let constraint = kids[is_pos + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Range)
            .cloned();
        if let Some(base) = base {
            let span = d.span();
            let base_name = self.kw(base);
            let (w, signed, _, is_real) = self.resolve_type(base, constraint.as_ref(), span);
            self.register_subtype_type(name, &base_name, constraint.as_ref(), w, signed, is_real);
        }
    }

    /// Register the subtype name from its resolved base. Record/array bases
    /// keep their TypeInfo (an array's constraint bounds its dims); a REAL
    /// base stays REAL (LRM 1076 §5.3: a subtype has its base's type — the
    /// range constraint does not change the representation, so
    /// `subtype POSITIVE_REAL is REAL range 0.0 to REAL'HIGH` must still be
    /// a 64-bit real, not a width-from-range vector); anything else becomes
    /// a width-constrained vector.
    fn register_subtype_type(
        &mut self,
        name: String,
        base_name: &str,
        constraint: Option<&SyntaxNode>,
        w: usize,
        signed: bool,
        is_real: bool,
    ) {
        match self.types.get(base_name).cloned() {
            // An enumeration subtype keeps the base's literal list (LRM
            // 1076 §5.3 — a subtype has its base's type, the range only
            // narrows the legal values): positions stay base-aligned, so
            // char literals, aggregates, and `'pos` of the subtype resolve
            // through the same literals as the base.
            Some(TypeInfo::Enum(lits)) => {
                self.types.insert(name.clone(), TypeInfo::Enum(lits));
            }
            Some(mut ti @ (TypeInfo::Record { .. } | TypeInfo::Array { .. })) => {
                // An array subtype's constraint bounds its objects:
                // carry it in the dims so signal declarations,
                // aggregates, and `'length` see the subtype's range,
                // not the unconstrained base's. A box `<>` constraint
                // adds nothing — keep the base dims.
                if let TypeInfo::Array {
                    depth, dims, asc, ..
                } = &mut ti
                {
                    if let Some(c) = constraint {
                        if !self.text(c).contains("<>") {
                            let cd = self.constraint_dims(c);
                            if !cd.is_empty() {
                                *depth = cd.iter().map(|(_, s)| (*s).max(1)).product();
                                *dims = cd;
                            }
                            // The subtype's own range also fixes the
                            // element order (the base type's is None —
                            // `array (natural range <>)`); record fields
                            // typed by the subtype index elements through
                            // it (`r.mantissa(0)` on a `(0 to 23)`
                            // subtype reads the first element, not the
                            // last).
                            if let Some(a) = self.constraint_ascending(c) {
                                *asc = Some(a);
                            }
                        }
                    }
                }
                // A record subtype's mark addresses fields through the
                // same per-field maps the base registered —
                // `rec_field_ty`/`rec_field_dims` key by type mark, so the
                // clone above leaves them missing under the subtype name
                // and `sub.field(k)` falls back to a zero low bound (LRM
                // 1076 §5.3: a subtype has its base's type).
                if matches!(self.types.get(base_name), Some(TypeInfo::Record { .. })) {
                    let tys: Vec<_> = self
                        .rec_field_ty
                        .iter()
                        .filter(|(k, _)| k.0 == base_name)
                        .map(|(k, v)| (k.1.clone(), v.clone()))
                        .collect();
                    for (f, v) in tys {
                        self.rec_field_ty.insert((name.clone(), f), v);
                    }
                    let dims: Vec<_> = self
                        .rec_field_dims
                        .iter()
                        .filter(|(k, _)| k.0 == base_name)
                        .map(|(k, v)| (k.1.clone(), v.clone()))
                        .collect();
                    for (f, v) in dims {
                        self.rec_field_dims.insert((name.clone(), f), v);
                    }
                }
                self.types.insert(name.clone(), ti);
            }
            _ if is_real => {
                self.types.insert(name.clone(), TypeInfo::Real);
            }
            _ => {
                if constraint.is_some() {
                    self.type_widths.insert(name.clone(), w.max(1));
                    // Keep the constrained range for vector subtypes:
                    // aggregates onto such signals and their `'range`
                    // loops need the low bound, not only the width.
                    if matches!(self.types.get(base_name), Some(TypeInfo::Vector { .. })) {
                        if let Some(c) = constraint {
                            if !self.text(c).contains("<>") {
                                let cd = self.constraint_dims(c);
                                if !cd.is_empty() {
                                    self.type_dims.insert(name.clone(), cd);
                                }
                            }
                        }
                    }
                }
                // Element width of a Vector-based subtype: `string`
                // subtypes are character arrays (8), others 1 —
                // `array_elem_width` consults this for value-shape
                // folds (`dims_from_init`). Recorded before `name`
                // moves into `types`.
                if let Some(e) = self.array_elem_width(base_name) {
                    self.type_elem.insert(name.clone(), e);
                }
                // Direction of the constrained range: element/slice
                // addressing of subtype-typed signals and record fields
                // must map indices to the right end (an ascending
                // subtype's element 0 is the most significant bits).
                if let Some(c) = constraint {
                    if let Some(asc) = self.constraint_ascending(c) {
                        self.type_asc.insert(name.clone(), asc);
                    }
                }
                self.types.insert(name.clone(), TypeInfo::Vector { signed });
            }
        }
        // A subtype of boolean is boolean (LRM 1076 §5.2.3): its left
        // value stays FALSE, so the object default follows the base.
        if matches!(self.types.get(base_name), Some(TypeInfo::Scalar))
            && self.bool_types.contains(base_name)
        {
            self.bool_types.insert(name);
        }
    }
}
