//! Record-type layout and field-select lowering: field offsets, type
//! paths, real-field bit ranges, the folded real-field extraction, and
//! the dotted-name field-select family. Pure move from `objects` and
//! `expr::name` (no logic changes).

use super::*;

impl<'a> Lower<'a> {
    /// If `tn` is (or is an access to) a record type, return the record type
    /// name — access-typed signals get implicit `.all` on field selects.
    pub(super) fn as_record(&self, tn: &str) -> Option<String> {
        // `X.field'subtype` where X is a record-typed signal: the field's type.
        if let Some((base, rest)) = tn.split_once('.') {
            let path: Vec<&str> = rest.split('.').collect();
            if let Some(ft) = self.record_type_at_path(base, &path) {
                if matches!(self.types.get(&ft), Some(TypeInfo::Record { .. })) {
                    return Some(ft);
                }
            }
        }
        // Selected type mark (`work.p.rec_t`): the bare item name is
        // registered, but the mark resolves in its own package first — the
        // bare-keyed map's last import wins and can shadow the item across
        // packages (see `type_mark_info`).
        let bare = tn.rsplit('.').next().unwrap_or(tn);
        if matches!(self.type_mark_info(tn), Some(TypeInfo::Record { .. })) {
            return Some(bare.to_string());
        }
        if let Some(inner) = self.access_inner.get(bare) {
            if matches!(self.types.get(inner), Some(TypeInfo::Record { .. })) {
                return Some(inner.clone());
            }
        }
        // `X'subtype` where X is a record-typed port/signal: adopt its record.
        if let Some(id) = self.sig_id(bare) {
            if let Some(rn) = self.sig_rec.get(&id) {
                return Some(rn.clone());
            }
        }
        None
    }

    /// If `tn` is an array type mark, return the bare type name: a bare
    /// constant of an array-of-records type keeps its array mark so an
    /// infix operator call on it dispatches to the array overload.
    pub(super) fn as_array_mark(&self, tn: &str) -> Option<String> {
        let bare = tn.rsplit('.').next().unwrap_or(tn);
        matches!(self.type_mark_info(tn), Some(TypeInfo::Array { .. })).then(|| bare.to_string())
    }

    /// If `tn` is (or is an access to) an array-of-records, return the element
    /// record type name (for `arr(i).field`).
    pub(super) fn as_elem_record(&self, tn: &str) -> Option<String> {
        let bare = tn.rsplit('.').next().unwrap_or(tn);
        let get = |t: &str| match self.types.get(t) {
            Some(TypeInfo::Array {
                elem_name: Some(en),
                ..
            }) => matches!(self.types.get(en), Some(TypeInfo::Record { .. })).then(|| en.clone()),
            _ => None,
        };
        // Selected type mark (`work.p.arr_t`): the mark resolves in its own
        // package first — the bare-keyed map's last import wins and can bind
        // another package's same-named array over a different element
        // record. The element's record-ness checks the same package's table
        // too: the consumer's scope may have merged only selected items, so
        // the element record need not be in the bare-keyed map yet.
        if tn.contains('.') {
            return self.selected_array_elem_record(tn);
        }
        get(tn).or_else(|| self.access_inner.get(bare).and_then(|i| get(i)))
    }

    /// Package-path resolution of a selected array mark's element record:
    /// `work.p.arr_t` resolves through `p`'s own type table, so another
    /// package's same-named array cannot shadow it (the bare-keyed map's
    /// last import wins). Returns None when the mark is absent there or
    /// its element is not a record.
    fn selected_array_elem_record(&self, tn: &str) -> Option<String> {
        let parts: Vec<&str> = tn.split('.').collect();
        let last = parts[parts.len() - 1];
        let p = self.pkgs.get(parts[parts.len() - 2])?;
        if crate::debug::TRACE_LOWER.load(std::sync::atomic::Ordering::Relaxed) {
            let hit = p.types.iter().find(|(k, _)| k == last);
            let anycase = p.types.iter().find(|(k, _)| k.eq_ignore_ascii_case(last));
            eprintln!(
                "[lower] as_elem_record_merged: pkg '{}' found, exact-key hit: {}, any-case hit: {}, types n={}",
                parts[parts.len() - 2],
                hit.is_some(),
                anycase.map(|(k, _)| k.clone()).unwrap_or_default(),
                p.types.len()
            );
        }
        let (
            _,
            TypeInfo::Array {
                elem_name: Some(en),
                ..
            },
        ) = p.types.iter().find(|(k, _)| k == last)?
        else {
            return None;
        };
        if crate::debug::TRACE_LOWER.load(std::sync::atomic::Ordering::Relaxed) {
            let rec = matches!(self.types.get(en), Some(TypeInfo::Record { .. }))
                || p.types.iter().any(|(n, t)| {
                    n.eq_ignore_ascii_case(en) && matches!(t, TypeInfo::Record { .. })
                });
            eprintln!(
                "[lower] as_elem_record_merged: array hit, elem '{en}', rec-check: {rec}, bare-elem-present: {}",
                matches!(self.types.get(en), Some(TypeInfo::Record { .. }))
            );
        }
        let rec = matches!(self.types.get(en), Some(TypeInfo::Record { .. }))
            || p.types
                .iter()
                .any(|(n, t)| n.eq_ignore_ascii_case(en) && matches!(t, TypeInfo::Record { .. }));
        rec.then(|| en.clone())
    }

    /// Element record mark of an array type mark for signal/variable/port
    /// registration, merging the element record's structure into scope when
    /// it resolves through a package: a selected mark (`work.p.arr_t`) can
    /// reach an element record the consumer never use'd, and downstream
    /// field selects (`arr(i).f`) walk its fields from the bare-keyed maps.
    pub(super) fn as_elem_record_merged(&mut self, tn: &str) -> Option<String> {
        let r = self.as_elem_record_merged_inner(tn);
        if crate::debug::TRACE_LOWER.load(std::sync::atomic::Ordering::Relaxed) && r.is_none() {
            eprintln!(
                "[lower] as_elem_record_merged: none for '{tn}' (bare-keyed array present: {}, pkgs: {:?})",
                matches!(
                    self.types.get(tn.rsplit('.').next().unwrap_or(tn)),
                    Some(TypeInfo::Array { .. })
                ),
                self.pkgs.keys().cloned().collect::<Vec<_>>()
            );
        }
        r
    }

    fn as_elem_record_merged_inner(&mut self, tn: &str) -> Option<String> {
        if tn.contains('.') {
            let parts: Vec<&str> = tn.split('.').collect();
            if parts.len() >= 2 {
                let last = parts[parts.len() - 1];
                if let Some(p) = self.pkgs.get(parts[parts.len() - 2]).cloned() {
                    if let Some((
                        _,
                        TypeInfo::Array {
                            elem_name: Some(en),
                            ..
                        },
                    )) = p.types.iter().find(|(k, _)| k == last)
                    {
                        let rec = matches!(self.types.get(en), Some(TypeInfo::Record { .. }))
                            || p.types.iter().any(|(n, t)| {
                                n.eq_ignore_ascii_case(en) && matches!(t, TypeInfo::Record { .. })
                            });
                        // The element record can be declared in a package
                        // the array's package only use'd (complex_float_pkg
                        // arrays over math_complex's complex): its structure
                        // is in NEITHER the bare-keyed map (the consumer's
                        // scope may predate or omit that use) nor the array's
                        // own package. Merge the declaring package's type
                        // structure so the returned mark is walkable by the
                        // downstream field selects.
                        if !rec {
                            let declaring = self
                                .pkgs
                                .values()
                                .find(|q| {
                                    q.types.iter().any(|(n, t)| {
                                        n.eq_ignore_ascii_case(en)
                                            && matches!(t, TypeInfo::Record { .. })
                                    })
                                })
                                .cloned();
                            if let Some(q) = declaring {
                                self.merge_package(&q, Some(en), false);
                            }
                        }
                        let rec = matches!(self.types.get(en), Some(TypeInfo::Record { .. }))
                            || p.types.iter().any(|(n, t)| {
                                n.eq_ignore_ascii_case(en) && matches!(t, TypeInfo::Record { .. })
                            });
                        if rec {
                            self.merge_package(&p, Some(last), false);
                            return Some(en.clone());
                        }
                        return None;
                    }
                    return None;
                }
            }
        }
        self.as_elem_record(tn)
    }

    /// Element type of an array-of-arrays type mark (`matrix_t` whose
    /// element is itself an array): the structural chain walker steps to
    /// the row type after the first index and addresses elements within
    /// the row by stride.
    pub(super) fn as_elem_array(&self, tn: &str) -> Option<String> {
        match self.type_mark_info(tn) {
            Some(TypeInfo::Array {
                elem_name: Some(en),
                ..
            }) if matches!(self.types.get(&en), Some(TypeInfo::Array { .. })) => Some(en),
            _ => None,
        }
    }

    /// Record type at the end of an array element chain (`mat_t` of
    /// `arr_t` of `rec_t` → `rec_t`): the innermost element of an
    /// array-of-arrays-of-records. A two-level composite stores and
    /// reads whole record elements (one memory row = one record), so the
    /// row-relative real-field ranges come from this record.
    pub(super) fn innermost_elem_record(&self, tn: &str) -> Option<String> {
        let mut cur = match self.type_mark_info(tn) {
            Some(TypeInfo::Array {
                elem_name: Some(en),
                ..
            }) => en.to_ascii_lowercase(),
            Some(TypeInfo::Record { .. }) => {
                return Some(tn.rsplit('.').next().unwrap_or(tn).to_ascii_lowercase())
            }
            _ => tn.rsplit('.').next().unwrap_or(tn).to_ascii_lowercase(),
        };
        for _ in 0..16 {
            match self.types.get(&cur) {
                Some(TypeInfo::Array {
                    elem_name: Some(en),
                    ..
                }) => cur = en.to_ascii_lowercase(),
                Some(TypeInfo::Record { .. }) => return Some(cur),
                _ => return None,
            }
        }
        None
    }

    /// Record type at the end of a field path rooted at a record-typed signal
    /// (`sig.a.b` → the type of field `b`).
    pub(super) fn record_type_at_path(&self, base: &str, path: &[&str]) -> Option<String> {
        let mut cur = match self.sig_id(base) {
            Some(id) => self.sig_rec.get(&id)?.clone(),
            // Record alias base (`alias LAW is AxiBus.WriteAddress;`).
            None => self.alias_rec.get(base)?.clone(),
        };
        for seg in path {
            cur = self
                .rec_field_ty
                .get(&(cur.clone(), seg.to_ascii_lowercase()))?
                .clone();
        }
        Some(cur)
    }

    /// Type mark of the field whose bit range contains `[lsb, msb]` in
    /// record type `tn` — the inverse of [`Self::record_field_offset`]'s
    /// packing (fields packed first-declared = MSB). Matches a full-field
    /// select exactly and a sub-slice of a field by containment (a slice
    /// keeps the field's own type). `None` when `tn` is not a record or no
    /// field's range contains the window.
    pub(super) fn record_field_ty_at_offset(&self, tn: &str, lsb: u64, msb: u64) -> Option<String> {
        let Some(TypeInfo::Record { fields, .. }) = self.types.get(tn) else {
            return None;
        };
        if fields.is_empty() {
            return None;
        }
        let total: usize = fields.iter().map(|f| f.1).sum();
        let mut run = 0usize;
        for (fn_, w, _) in fields {
            let w = *w;
            let flo = (total - run - w) as u64;
            let fhi = (total - run) as u64 - 1;
            if lsb >= flo && msb <= fhi && msb >= lsb {
                return self
                    .rec_field_ty
                    .get(&(tn.to_string(), fn_.clone()))
                    .cloned();
            }
            run += w;
        }
        None
    }

    /// Offset (lsb, width) of a (possibly nested) record field path inside
    /// record type `tn`; fields are packed first-declared = MSB.
    pub(super) fn record_field_offset(&self, tn: &str, segs: &[&str]) -> Option<(usize, usize)> {
        let mut cur = tn.to_string();
        let mut base_lsb = 0usize;
        for (si, seg) in segs.iter().enumerate() {
            let TypeInfo::Record { fields, .. } = self.types.get(&cur)? else {
                return None;
            };
            // Protected type (registered as an empty record): any member
            // select is an opaque placeholder.
            if fields.is_empty() {
                return Some((0, 32));
            }
            let total: usize = fields.iter().map(|f| f.1).sum();
            let mut run = 0usize;
            let mut found: Option<(usize, usize, Option<String>)> = None;
            for (fn_, w, _) in fields {
                let lsb = total - run - w;
                if fn_ == seg {
                    found = Some((
                        lsb,
                        *w,
                        self.rec_field_ty.get(&(cur.clone(), fn_.clone())).cloned(),
                    ));
                    break;
                }
                run += *w;
            }
            let (lsb, w, fty) = found?;
            base_lsb += lsb;
            if si + 1 < segs.len() {
                cur = fty?;
            } else {
                return Some((base_lsb, w));
            }
        }
        None
    }

    /// Type mark of the leaf field selected by `segs` in record type `tn`
    /// (the same walk as [`Self::record_field_offset`]).
    pub(super) fn record_field_ty(&self, tn: &str, segs: &[&str]) -> Option<String> {
        let mut cur = tn.to_string();
        for (si, seg) in segs.iter().enumerate() {
            let TypeInfo::Record { fields, .. } = self.types.get(&cur)? else {
                return None;
            };
            if fields.is_empty() {
                return None;
            }
            let (fn_, _, _) = fields.iter().find(|(fn_, _, _)| fn_ == seg)?;
            let fty = self
                .rec_field_ty
                .get(&(cur.clone(), fn_.clone()))
                .cloned()?;
            if si + 1 < segs.len() {
                cur = fty;
            } else {
                return Some(fty);
            }
        }
        None
    }

    /// Inclusive bit ranges of real-typed leaves within record type `tn`
    /// (first field = MSB, like [`Self::record_fields_of_type`]). Nested
    /// record fields recurse with the outer offset. The simulator decodes
    /// those slices as IEEE-754 reals; everything else as a bit pattern.
    pub(super) fn record_real_ranges(&self, tn: &str) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        self.collect_real_ranges(tn, 0, &mut out);
        out
    }

    /// Type mark of a record-typed constant/generic root (`C_WIDE`).
    /// `None` when the name is not a known constant of a record type.
    pub(super) fn const_record_ty_of(&self, b0: &str) -> Option<String> {
        let lc = b0.rsplit('.').next().unwrap_or(b0).to_ascii_lowercase();
        let tn = self.const_types.get(&lc)?.clone();
        matches!(self.types.get(&tn), Some(TypeInfo::Record { .. })).then_some(tn)
    }

    /// Element count of a (possibly nested) record field path's leaf when
    /// the leaf is an array type: the field's decl constraint dims, else
    /// the field type's own array dims, else a constrained subtype's dims.
    /// `None` keeps the caller's bit-width fallback (scalar leaf or an
    /// unconstrained array field).
    pub(super) fn record_field_elem_count(&self, tn: &str, path: &[&str]) -> Option<u64> {
        let mut cur = tn.to_string();
        for seg in &path[..path.len() - 1] {
            cur = self
                .rec_field_ty
                .get(&(cur.clone(), seg.to_ascii_lowercase()))?
                .clone();
        }
        let last = path.last()?.to_ascii_lowercase();
        let fty = self.rec_field_ty.get(&(cur.clone(), last.clone()))?.clone();
        let dims = self
            .rec_field_dims
            .get(&(cur, last))
            .cloned()
            .or_else(|| match self.types.get(&fty) {
                Some(TypeInfo::Array { dims, .. }) if !dims.is_empty() => Some(dims.clone()),
                _ => None,
            })
            .or_else(|| self.type_dims.get(&fty).cloned())?;
        dims.first().map(|&(_, sz)| sz.max(1) as u64)
    }

    pub(super) fn collect_real_ranges(&self, tn: &str, base: usize, out: &mut Vec<(u32, u32)>) {
        let Some(TypeInfo::Record { fields, .. }) = self.types.get(tn) else {
            return;
        };
        let total: usize = fields.iter().map(|f| f.1).sum();
        let mut run = 0usize;
        for (fn_, w, _) in fields {
            let lsb = total - run - w;
            let fty = self
                .rec_field_ty
                .get(&(tn.to_string(), fn_.clone()))
                .cloned();
            match fty.as_deref().map(|t| self.types.get(t)) {
                Some(Some(TypeInfo::Real)) => {
                    out.push(((base + lsb) as u32, (base + lsb + w - 1) as u32));
                }
                Some(Some(TypeInfo::Record { .. })) => {
                    self.collect_real_ranges(fty.as_deref().unwrap_or(""), base + lsb, out);
                }
                _ => {}
            }
            run += w;
        }
    }

    /// Whether every field of record type `tn` is real (nested record
    /// fields included): its values are entirely f64 words, so a
    /// whole-value real mark cannot mislabel a non-real field.
    pub(super) fn record_all_real(&self, tn: &str) -> bool {
        let Some(TypeInfo::Record { fields, .. }) = self.types.get(tn) else {
            return false;
        };
        !fields.is_empty()
            && fields.iter().all(|(fn_, _, _)| {
                let Some(fty) = self.rec_field_ty.get(&(tn.to_string(), fn_.clone())) else {
                    return false;
                };
                match self.types.get(fty) {
                    Some(TypeInfo::Real) => true,
                    Some(TypeInfo::Record { .. }) => self.record_all_real(fty),
                    _ => false,
                }
            })
    }
    /// Lowercase the field path and resolve its bit offset in `tn`.
    pub(super) fn field_path_offset(
        &self,
        tn: &str,
        fields_path: &[&str],
    ) -> Option<(usize, usize)> {
        let path: Vec<String> = fields_path.iter().map(|s| s.to_ascii_lowercase()).collect();
        let path_refs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
        self.record_field_offset(tn, &path_refs)
    }

    /// The remaining dotted-name roots: protected-state member placeholder,
    /// package-level signal/shared-variable placeholder, and a record-
    /// typed constant/generic root (`rec_const.field` slices the literal).
    pub(super) fn field_placeholder_or_const(
        &self,
        base: &str,
        fields_path: &[&str],
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let field = fields_path.join(".").to_ascii_lowercase();
        // Nested member select rooted at a protected-type state
        // variable (`st.ptr`, `st` a record-typed state field):
        // placeholder (not simulated).
        if env.get(base).is_none() {
            if let Some(t) = self.prot_body_ctx.clone() {
                if let Some(pt) = self.prot_types.get(&t) {
                    if pt.fields.iter().any(|(n, _, _, _)| *n == base) {
                        return Some(Expr::Lit(Value::x(32)));
                    }
                }
            }
        }
        // Package-level signal / shared variable: record-field or
        // protected-type member select lowers to a placeholder
        // (not simulated).
        if let Some(tn) = self.pkg_sig_types.get(base).cloned() {
            if let Some(TypeInfo::Record { fields, .. }) = self.types.get(&tn) {
                if let Some((_, w, _)) = fields.iter().find(|(fn_, _, _)| *fn_ == field) {
                    return Some(Expr::Lit(Value::x((*w).max(1))));
                }
                return Some(Expr::Lit(Value::x(32)));
            }
        }
        if let (Some(v), Some(tn)) = (
            self.consts.get(base).cloned(),
            self.const_types.get(base).cloned(),
        ) {
            // `rec_const.field` (nested: `c.a.b`) on a record-typed
            // constant/generic: slice the literal value directly. A
            // real-typed field folds to a real literal instead — the
            // bit-slice drops the Value's real flag, and the fold reads
            // the f64 bits back as an integer (`C_ALPHA := C_PARAMETERS
            // .alpha` then multiplies as 4.58e18, the alpha_filter
            // golden-model garbage).
            let layout = self.const_rec_layout.get(base);
            let offset = layout
                .and_then(|fields| {
                    let total: usize = fields.iter().map(|f| f.2).sum();
                    let mut run = 0usize;
                    for (n, _, w) in fields {
                        let lsb = total - run - w;
                        if *n == fields_path[0] {
                            return Some((lsb, *w));
                        }
                        run += w;
                    }
                    None
                })
                .or_else(|| self.field_path_offset(&tn, fields_path));
            if let Some((lsb, w)) = offset {
                let real_leaf = self.record_field_ty(&tn, fields_path).is_some_and(|fty| {
                    fty == "real" || matches!(self.types.get(&fty), Some(TypeInfo::Real))
                });
                if real_leaf && w == 64 {
                    if let Some(f) = const_field_f64(&v, lsb) {
                        return Some(Expr::Real(f));
                    }
                }
                return Some(lit_sel(Expr::Lit(v), lsb, w));
            }
        }
        None
    }
}

/// The f64 value of a real record field at bit offset `lsb` in a folded
/// record constant: `None` when any of the 64 bits is unknown (the caller
/// falls back to the plain bit-slice, which folds to X).
pub(super) fn const_field_f64(v: &Value, lsb: usize) -> Option<f64> {
    let mut bits: u64 = 0;
    for k in (0..64).rev() {
        match v.bit(lsb + k) {
            V0 => bits <<= 1,
            V1 => bits = (bits << 1) | 1,
            _ => return None,
        }
    }
    Some(f64::from_bits(bits))
}

/// A bit-window select `e(msb downto lsb)` as a lowered `Expr::Sel` with
/// literal bounds.
pub(super) fn lit_sel(e: Expr, lsb: usize, w: usize) -> Expr {
    Expr::Sel {
        e: Box::new(e),
        msb: Box::new(Expr::Lit(Value::from_u64(32, (lsb + w - 1) as u64))),
        lsb: Box::new(Expr::Lit(Value::from_u64(32, lsb as u64))),
    }
}
