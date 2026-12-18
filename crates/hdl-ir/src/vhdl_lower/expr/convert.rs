//! The edge/conversion family of the VHDL call dispatch: edge probes,
//! integer/real conversions, and the resize forms. Split from `dispatch`
//! (which keeps the fname routing and the indexing/shift/operator/alias
//! families) when the file outgrew the module limit; the helpers return
//! `None` when their name/arity guard does not hold, reproducing the
//! dispatch's fall-through.

use super::*;

impl<'a> Lower<'a> {
    /// Edge-detection function forms.
    pub(super) fn edge_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        match (fname, args.len()) {
            ("rising_edge", 1) => Some(Expr::Rising(Box::new(args[0].clone()))),
            ("falling_edge", 1) => Some(Expr::Falling(Box::new(args[0].clone()))),
            _ => None,
        }
    }

    /// Integer type conversions.
    pub(super) fn int_convert_call(
        &self,
        fname: &str,
        args: &[Expr],
        arg_nodes: &[SyntaxNode],
    ) -> Option<Expr> {
        if !matches!(
            fname,
            "to_integer" | "conv_integer" | "integer" | "natural" | "positive"
        ) || args.len() != 1
        {
            return None;
        }
        // A signed-typed operand must sign-extend. Inside a function body
        // the operand is a frame slot whose flags read unsigned
        // (`sig_flags_len` carries no type registry for locals), so the
        // runtime ToInt read the two's-complement bits unsigned:
        // conv_integer(-107 as a 10-bit signed) returned +917, and the
        // design's CORDIC_PHASE phase decode turned every negative phase
        // into 2π − |phase| (the multi_phase census family). The `Signed`
        // marker is what the `Expr::Signed` flags arm answers — the same
        // shape a `signed(x)` type conversion lowers to; flat signals keep
        // their recorded signedness, so this only restores what the tree
        // already knew in process contexts.
        // A record-field selected name (`r.field`, optionally sliced) carries
        // the field's declared subtype mark at the call: a `signed` field
        // must convert as signed. `int_arg_signed` skips dotted names, so the
        // lowered argument's field window answers instead.
        let field_signed = args
            .first()
            .is_some_and(|e| self.sel_field_signed(e) == Some(true));
        if field_signed || arg_nodes.first().is_some_and(|n| self.int_arg_signed(n)) {
            return Some(Expr::ToInt(Box::new(Expr::Signed(Box::new(
                args[0].clone(),
            )))));
        }
        Some(Expr::ToInt(Box::new(args[0].clone())))
    }

    /// Whether the conversion argument's type mark is `signed`: the base
    /// object's recorded declared signedness (formals included —
    /// `install_fn_slots` records it), a constant's type mark, or a call
    /// operand's unique return type mark. Field selects stay unwrapped —
    /// the field's own type is not classified here.
    pub(super) fn int_arg_signed(&self, n: &SyntaxNode) -> bool {
        let t = self.text(n);
        if t.contains('.') {
            return false;
        }
        let base = t
            .split(|c: char| c == '(' || c.is_whitespace())
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if base.is_empty() {
            return false;
        }
        if let Some(id) = self.sig_id(&base) {
            if let Some(s) = self.sig_signed.get(&id) {
                return *s;
            }
        }
        if let Some(ty) = self.const_types.get(&base) {
            return ty.eq_ignore_ascii_case("signed");
        }
        // A call operand: the callee's return type mark, when all visible
        // candidates agree (the call_record_return_type convention —
        // several marks stay unresolved rather than risk a wrong pick).
        let mut ret: Option<&str> = None;
        let mut multi = false;
        if let Some((_, cands)) = self.func_cands(&base) {
            for f in cands {
                let r = f.ret_ty.as_str();
                if r.is_empty() || ret == Some(r) {
                    continue;
                }
                if ret.is_some() {
                    multi = true;
                }
                ret = Some(r);
            }
        }
        if !multi {
            if let Some(cands) = self.funcs_ce.get(&base) {
                for f in cands.iter() {
                    let r = f.ret_ty.as_str();
                    if r.is_empty() || ret == Some(r) {
                        continue;
                    }
                    if ret.is_some() {
                        multi = true;
                    }
                    ret = Some(r);
                }
            }
        }
        !multi && ret == Some("signed")
    }

    /// Real/fixed/float conversions: `x * 1.0` (real-typed f64).
    /// `real(x)` is a value conversion (LRM 8.6) — integer bits do
    /// NOT pass through unchanged; a bit-identical passthrough made
    /// `RETURN conv_float(real(arg))` call itself with the same
    /// integer and recurse forever.
    pub(super) fn real_convert_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        match (fname, args.len()) {
            ("to_real" | "real" | "to_ufixed" | "to_sfixed" | "to_float", n) if n > 0 => {
                Some(as_real(args[0].clone()))
            }
            ("resize", 3) => Some(as_real(args[0].clone())),
            _ => None,
        }
    }

    /// Vector resize/convert forms with an explicit target width.
    pub(super) fn resize_call(
        &self,
        fname: &str,
        args: &[Expr],
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        // `to_slv(x)`: bit-identical view as std_logic_vector.
        if fname == "to_slv" && args.len() == 1 {
            return Some(args[0].clone());
        }
        let width = |args: &[Expr]| {
            self.ce_env(&args[1], env)
                .and_then(|w| w.to_u64())
                .unwrap_or(32) as usize
        };
        if matches!(
            fname,
            "to_unsigned" | "conv_unsigned" | "conv_std_logic_vector"
        ) && args.len() == 2
        {
            return Some(Expr::Resize {
                e: Box::new(args[0].clone()),
                width: width(args),
                signed: false,
            });
        }
        if matches!(fname, "to_signed" | "conv_signed") && args.len() == 2 {
            // std_logic_arith conv_signed keeps the VALUE: an unsigned
            // (or untracked std_logic_vector) operand zero-extends into
            // the wider signed; a signed operand sign-extends. Integer
            // args convert by value, i.e. signed semantics. A hardcoded
            // sign-extend turned unsigned 255 into -1 (the all-ones
            // pattern reinterpreted) inside integer_to_float.
            let signed = match &args[0] {
                Expr::Sig(s) => self.sig_signed.get(s).copied().unwrap_or(false),
                Expr::Signed(_) => true,
                Expr::Resize { signed, .. } => *signed,
                // `r.field(…)` / a slice of it: the field's declared
                // signedness answers (e.g. `conv_signed(a.mantissa(0 TO
                // 16), w)` over an `unsigned` field must zero-extend).
                // An untrackable Sel shape falls back to the vendor's
                // untyped-source rule: zero-extend.
                Expr::Sel { .. } => self.sel_field_signed(&args[0]).unwrap_or(false),
                _ => true,
            };
            return Some(Expr::Resize {
                e: Box::new(args[0].clone()),
                width: width(args),
                signed,
            });
        }
        None
    }

    /// Static type of a signal, if tracked (`sig_type` name → `types`).
    fn sig_kind(&self, s: &SigId) -> Option<TypeInfo> {
        let tn = self.sig_type.get(s)?;
        self.types.get(tn).cloned()
    }

    /// Mixed vector×integer `*`: one side is an integer operand (a literal —
    /// the universal-integer slot in VHDL lowering — or a 32-bit integer
    /// signal/constant) and the other a vector signal. The vendor's
    /// `*"(vector, integer)` overload returns the vector's own length
    /// (`conv_integer(l) * r` then `conv_signed(.., l'length)`), so the
    /// kernel's widened L+R+1 product must be trimmed to that width —
    /// otherwise a mismatched-length assignment keeps the HIGH bits of a
    /// product width the vendor never produced (tb_multi_phase_generator:
    /// `phase_increment_i * channel` landed 0). Integer×integer muls keep
    /// the widened product: `conv_unsigned(16#11111111# * (i+1), 32)` trims
    /// value-wise at the conversion.
    pub(super) fn wrap_mixed_int_mul(&self, op: BinOp, l: &Expr, r: &Expr) -> Option<Expr> {
        if op != BinOp::Mul {
            return None;
        }
        let int_side = |e: &Expr| match e {
            Expr::Lit(_) => true,
            // Integer constants fold to a signedness-marked literal
            // (`G_MAX_SHIFT` → Signed{Lit(16)}); the arith-sign walk never
            // marks a bare literal (sel_field_signed answers None for it),
            // so Signed{Lit} is unambiguously the integer-constant fold.
            Expr::Signed(inner) if matches!(&**inner, Expr::Lit(_)) => true,
            Expr::Sig(s) => matches!(self.sig_kind(s), Some(TypeInfo::Integer { .. })),
            _ => false,
        };
        let vec_side = |e: &Expr| match e {
            Expr::Sig(s) => matches!(self.sig_kind(s), Some(TypeInfo::Vector { .. })),
            _ => false,
        };
        let v = if int_side(l) && vec_side(r) {
            r
        } else if int_side(r) && vec_side(l) {
            l
        } else {
            return None;
        };
        let Expr::Sig(id) = v else {
            return None;
        };
        let width = (*self.sig_width.get(id)?).max(1);
        let signed = match self.sig_kind(id) {
            Some(TypeInfo::Vector { signed }) => signed,
            _ => self.sig_signed.get(id).copied().unwrap_or(false),
        };
        Some(Expr::Resize {
            e: Box::new(Expr::Bin {
                op: BinOp::Mul,
                l: Box::new(l.clone()),
                r: Box::new(r.clone()),
            }),
            width,
            signed,
        })
    }

    /// Mark arithmetic operands of signed static type with the `Signed`
    /// flag: the kernel's expression-flag walk reports a `Sel` operand
    /// unsigned, so a record-field select of a `signed` field used as e.g.
    /// the left operand of `*` (`l.data * r.data` inside a record overload)
    /// would otherwise fold the product unsigned.
    pub(super) fn mark_arith_operands(&self, op: BinOp, l: Expr, r: Expr) -> (Expr, Expr) {
        if !matches!(
            op,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Rem
        ) {
            return (l, r);
        }
        let mark = |e: Expr| {
            if !matches!(e, Expr::Signed(_)) && self.sel_field_signed(&e) == Some(true) {
                Expr::Signed(Box::new(e))
            } else {
                e
            }
        };
        (mark(l), mark(r))
    }

    /// The signedness of a record-field select argument (`r.field`,
    /// optionally sliced): the innermost `Sel` directly over a record `Sig`
    /// identifies the field by its exact bit window (fields are packed
    /// first-declared = MSB, matching `record_field_offset`); the field's
    /// declared signedness answers. `None` when the base is not a record
    /// signal or the window does not match a field — the caller falls back.
    pub(super) fn sel_field_signed(&self, e: &Expr) -> Option<bool> {
        // Walk the Sel chain down to its record `Sig` base: `r.f(0 TO n)`
        // lowers to a slice Sel over the field-select Sel, and the FIELD
        // is identified by the innermost Sel's exact bit window. An
        // array-element select in between (`arr(i).field`) lowers to a
        // Sel over an `Idx`; the window stays element-relative, so the
        // walk continues through `Idx` and classifies against the
        // array's element record type.
        let mut cur = e;
        loop {
            let Expr::Sel { e: base, msb, lsb } = cur else {
                return None;
            };
            match &**base {
                Expr::Sig(s) => {
                    match self.sig_rec.get(s) {
                        Some(tn) => match self.types.get(tn) {
                            Some(TypeInfo::Record { fields, .. }) => {
                                return self.field_signed_in(fields, msb, lsb)
                            }
                            _ => return None,
                        },
                        // A slice of a bare (non-record) signal keeps the
                        // signal's own declared signedness: `u(0 TO n)`
                        // over an `unsigned` signal is unsigned.
                        None => return self.sig_signed.get(s).copied(),
                    }
                }
                // A slice over a field select (`r.f(0 TO n)`) lowers to
                // a slice Sel wrapping the field-select Sel; the inner
                // field select's window already identifies the field,
                // so continue the walk and classify on it.
                Expr::Sel { .. } => cur = base,
                Expr::Idx { e: arr, .. } => {
                    if let Expr::Sig(s) = &**arr {
                        // An array-of-records element select: the element
                        // record type comes from `sig_elem_rec` (recorded
                        // at the declaration); a record base (`sig_rec`)
                        // means the Idx sat inside another field select.
                        let tn = match self.sig_elem_rec.get(s) {
                            Some(tn) => tn.clone(),
                            None => {
                                let an = self.sig_rec.get(s)?;
                                let TypeInfo::Array { elem_name, .. } = self.types.get(an)? else {
                                    return None;
                                };
                                elem_name.clone()?
                            }
                        };
                        let TypeInfo::Record { fields, .. } = self.types.get(&tn)? else {
                            return None;
                        };
                        return self.field_signed_in(fields, msb, lsb);
                    }
                    cur = arr;
                }
                _ => return None,
            }
        }
    }

    /// Which field of `fields` (packed first-declared = MSB) covers the
    /// exact `msb/lsb` window, and its declared signedness. `None` when
    /// the window matches no field — the caller falls back.
    fn field_signed_in(
        &self,
        fields: &[(String, usize, bool)],
        msb: &Expr,
        lsb: &Expr,
    ) -> Option<bool> {
        let env = HashMap::new();
        let m = self.ce_env(msb, &env)?.to_u64()? as i64;
        let l = self.ce_env(lsb, &env)?.to_u64()? as i64;
        let total: i64 = fields.iter().map(|f| f.1 as i64).sum();
        let mut hi = total - 1;
        for (_, w, signed) in fields {
            let lo = hi - *w as i64 + 1;
            if m == hi && l == lo {
                return Some(*signed);
            }
            hi = lo - 1;
        }
        None
    }

    /// `resize(x, w)` — signedness inherited from the operand — and
    /// `signed(x)`, which keeps the bits but marks signed semantics.
    pub(super) fn resize_signed_call(
        &self,
        fname: &str,
        args: &[Expr],
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        if fname == "resize" && args.len() == 2 {
            let w = self
                .ce_env(&args[1], env)
                .and_then(|w| w.to_u64())
                .unwrap_or(32) as usize;
            let signed = match &args[0] {
                Expr::Sig(s) => self.sig_signed.get(s).copied().unwrap_or(false),
                Expr::Signed(_) => true,
                Expr::Resize { signed, .. } => *signed,
                _ => false,
            };
            return Some(Expr::Resize {
                e: Box::new(args[0].clone()),
                width: w,
                signed,
            });
        }
        // `signed(x)` keeps the bits but marks signed semantics.
        if fname == "signed" && args.len() == 1 {
            return Some(Expr::Signed(Box::new(args[0].clone())));
        }
        None
    }

    /// Other type conversions are bit-identical.
    pub(super) fn type_convert_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        if args.len() != 1 {
            return None;
        }
        if matches!(
            fname,
            "std_logic_vector"
                | "std_ulogic_vector"
                | "unsigned"
                | "bit_vector"
                | "std_logic"
                | "bit"
                | "boolean"
                | "string"
                | "char"
        ) {
            return Some(args[0].clone());
        }
        // A user type or subtype used as a conversion (`exponent_t(w(1 to
        // 8))`): bit-identical like the built-in vector conversions. A
        // subprogram sharing the type's name stays a call.
        if self.types.contains_key(fname) && !self.has_visible_fn(fname) {
            return Some(args[0].clone());
        }
        None
    }
}
