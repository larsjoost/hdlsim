//! The fname dispatch tail of VHDL call lowering: after the sequential
//! early-return routes in `super::call`, the call name selects between
//! signal indexing, shift/rotate and vendor-shift folds, edge and type
//! conversions, resizes, operator-symbol calls, subprogram aliases, and
//! the plain runtime call. Family helpers mirror the original match-arm
//! order; each returns `None` when its name/arity guard does not hold,
//! reproducing the match's fall-through.

use super::*;
use hdl_syntax::expect_invariant;

impl<'a> Lower<'a> {
    /// The fname dispatch, in the original match-arm order: the signal-
    /// index guard first (it is a catch-all guard, so it must win over
    /// the fname-specific arms), then the shift/conversion/operator/
    /// alias families, and finally the plain call. Each family helper
    /// returns `None` when its name/arity guard does not hold, which
    /// reproduces the match's fall-through to the next arm.
    pub(super) fn dispatch_call(
        &mut self,
        base_id: Option<SigId>,
        fname: String,
        args: Vec<Expr>,
        arg_nodes: &[SyntaxNode],
        named: &NamedArgs,
        env: &HashMap<String, Value>,
    ) -> Expr {
        // Indexed write/read of a signal: v(i) → Idx; multi-dimensional
        // v(i, j, …) → flat index ((i-lo0)*n1 + (j-lo1))*… via sig_dims.
        // A name that is also a declared function stays a call in call
        // position: inside the function's own body the name resolves to
        // the result slot (slot 0), which must not turn a recursive call
        // into an index of that slot.
        if let Some(base) = base_id {
            if !args.is_empty() && !self.has_visible_fn(&fname) {
                return self.signal_index_call(base, &fname, &args);
            }
        }
        if let Some(ex) = self.shift_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.vendor_shift_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.edge_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.int_convert_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.real_convert_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.resize_call(&fname, &args, env) {
            return ex;
        }
        if let Some(ex) = self.resize_signed_call(&fname, &args, env) {
            return ex;
        }
        if let Some(ex) = self.type_convert_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.operator_call(&fname, &args) {
            return ex;
        }
        if let Some(ex) = self.unary_op_call(&fname, &args, arg_nodes) {
            return ex;
        }
        if let Some(ex) = self.alias_call(&fname, &args, arg_nodes) {
            return ex;
        }
        if let Some(ex) = self.math_real_call(&fname, &args) {
            return ex;
        }
        self.plain_call(fname, args, arg_nodes, named)
    }

    /// Bodiless `ieee.math_real` transcendentals (`sqrt`, `log`, `arctan`,
    /// …): the embedded spec declares them without bodies — the comment at
    /// the spec says their calls lower to the simulator's real-math
    /// builtins, which is this route. A design function with a body
    /// (direct or through a merged package) shadows the builtin and keeps
    /// the plain call; so does any other arity.
    fn math_real_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        if self.design_fn_has_body(fname) {
            return None;
        }
        let arity = match fname {
            "arctan" => 1..=2,
            "sqrt" | "log" | "log2" | "log10" | "exp" | "sin" | "cos" | "tan" | "arcsin"
            | "arccos" | "floor" | "ceil" => 1..=1,
            _ => return None,
        };
        if !arity.contains(&args.len()) {
            return None;
        }
        Some(Expr::Call {
            name: format!("$mathreal::{fname}"),
            args: args.to_vec(),
            shapes: Vec::new(),
        })
    }

    /// Whether a design subprogram with a body (not a bodiless forward
    /// stub) is visible under `fname`, in this file's scoped direct map
    /// or any merged package. Package-only functions register in
    /// `funcs_ce` (see the field docs in `env.rs`).
    fn design_fn_has_body(&self, fname: &str) -> bool {
        let has_body = |cands: &Vec<FuncIr>| cands.iter().any(|f| !crate::ir::is_bodiless(&f.body));
        self.func_cands(fname).is_some_and(|(_, c)| has_body(c))
            || self
                .funcs_ce
                .get(&fname.to_ascii_lowercase())
                .is_some_and(|c| c.iter().any(|f| !crate::ir::is_bodiless(&f.body)))
    }

    /// Signal indexing under the dispatch's first guard: multi-
    /// dimensional flat indexing via `sig_dims`, then single-index
    /// element select, then the plain call fallback.
    fn signal_index_call(&mut self, base: SigId, fname: &str, args: &[Expr]) -> Expr {
        // 1-D arrays of multi-bit elements must scale the element select
        // (`elem_sel`): the flat fold's raw `Idx` reads one bit at flat
        // position k, which for a 32-bit-element array is one bit of
        // element 0, not element k. Mem-backed arrays keep the fold (the
        // kernel's `Idx` on a memory reads whole words); multi-dimensional
        // bases keep it too.
        if args.len() == 1 && !self.mems.contains_key(&base) {
            let k = &args[0];
            if let Some(se) = self.elem_sel(base, k) {
                return se;
            }
            return Expr::Idx {
                e: Box::new(Expr::Sig(base)),
                i: Box::new(k.clone()),
            };
        }
        if let Some(ex) = self.flat_index_call(base, args) {
            return ex;
        }
        Expr::Call {
            name: fname.to_string(),
            args: args.to_vec(),
            shapes: Vec::new(),
        }
    }

    /// Multi-dimensional index fold: ((i-lo0)*n1 + (j-lo1))*… over the
    /// recorded per-dimension (low, size) pairs. A shape-bound subprogram
    /// formal has no recorded dims — its shape arrives with the call — so
    /// the fold reads the callee's hidden per-dimension (lo, size) slots
    /// bound by `fill_hidden` at runtime.
    fn flat_index_call(&self, base: SigId, args: &[Expr]) -> Option<Expr> {
        if args.is_empty() {
            return None;
        }
        if let Some(bd) = self.formal_dims.get(&base) {
            if bd.len() == args.len() {
                let pairs: Vec<(Expr, Expr)> = bd
                    .iter()
                    .map(|&(lo, n)| (Expr::Sig(lo), Expr::Sig(n)))
                    .collect();
                return Some(self.fold_flat_index(base, args, &pairs));
            }
        }
        let dims = self.sig_dims.get(&base).cloned()?;
        if dims.len() != args.len() {
            return None;
        }
        let pairs: Vec<(Expr, Expr)> = dims
            .iter()
            .map(|&(lo, n)| {
                (
                    Expr::Lit(Value::from_u64(32, lo.max(0) as u64)),
                    Expr::Lit(Value::from_u64(32, (n).max(1) as u64)),
                )
            })
            .collect();
        Some(self.fold_flat_index(base, args, &pairs))
    }

    /// The fold body shared by the static (literal) and shape-bound
    /// (hidden-slot) dimension sources: each step multiplies the
    /// accumulated flat index by this dimension's size and adds the
    /// rebased argument, then one raw `Idx` reads/writes that flat
    /// position.
    fn fold_flat_index(&self, base: SigId, args: &[Expr], pairs: &[(Expr, Expr)]) -> Expr {
        let mut flat: Option<Expr> = None;
        for (arg, (lo, n)) in args.iter().zip(pairs.iter()) {
            let a = Expr::Bin {
                op: BinOp::Sub,
                l: Box::new(arg.clone()),
                r: Box::new(lo.clone()),
            };
            flat = Some(match flat {
                None => a,
                Some(f) => Expr::Bin {
                    op: BinOp::Add,
                    l: Box::new(Expr::Bin {
                        op: BinOp::Mul,
                        l: Box::new(f),
                        r: Box::new(n.clone()),
                    }),
                    r: Box::new(a),
                },
            });
        }
        Expr::Idx {
            e: Box::new(Expr::Sig(base)),
            i: Box::new(expect_invariant!(
                flat,
                "dims.len() == args.len() and args is non-empty, so the fold assigned flat",
            )),
        }
    }

    /// Shift/rotate function forms from std_logic_arith & co.
    fn shift_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        let op = match fname {
            "shift_left" | "sll" | "sla" if args.len() == 2 => BinOp::Shl,
            "shift_right" | "srl" if args.len() == 2 => BinOp::Shr,
            "sra" if args.len() == 2 => BinOp::Sar,
            "rotate_left" | "rol" if args.len() == 2 => BinOp::Rol,
            "rotate_right" | "ror" if args.len() == 2 => BinOp::Ror,
            _ => return None,
        };
        Some(Expr::Bin {
            op,
            l: Box::new(args[0].clone()),
            r: Box::new(args[1].clone()),
        })
    }

    /// Vendor-package vector shifts: `SHR(vec, n)` / `SHL(vec, n)`
    /// from the std_logic_arith idiom play the same role as
    /// shift_right/shift_left — fold them to plain shifts so they
    /// never reach runtime dispatch. Delegating overload bodies
    /// (`RETURN SHR(arg, conv_unsigned(count, arg'length))`) have no
    /// type-correct dispatch target — the visible overloads are the
    /// delegators themselves — and a folded shift terminates by
    /// construction. A record-typed first actual
    /// (shr(float_t, natural) families) must stay a real call: the
    /// record's flattened width can coincide with a vector's, and a
    /// folded shift would mangle the record's fields.
    fn vendor_shift_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        if !matches!(fname, "shr" | "shl") || args.len() != 2 {
            return None;
        }
        let record = match &args[0] {
            Expr::Sig(s) => self.sig_rec.contains_key(s),
            _ => false,
        };
        if record {
            return Some(Expr::Call {
                name: fname.to_string(),
                args: args.to_vec(),
                shapes: Vec::new(),
            });
        }
        Some(Expr::Bin {
            op: if fname == "shl" {
                BinOp::Shl
            } else {
                BinOp::Shr
            },
            l: Box::new(args[0].clone()),
            r: Box::new(args[1].clone()),
        })
    }

    /// Edge-detection function forms.
    fn edge_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        match (fname, args.len()) {
            ("rising_edge", 1) => Some(Expr::Rising(Box::new(args[0].clone()))),
            ("falling_edge", 1) => Some(Expr::Falling(Box::new(args[0].clone()))),
            _ => None,
        }
    }

    /// Integer type conversions.
    fn int_convert_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        if !matches!(
            fname,
            "to_integer" | "conv_integer" | "integer" | "natural" | "positive"
        ) || args.len() != 1
        {
            return None;
        }
        Some(Expr::ToInt(Box::new(args[0].clone())))
    }

    /// Real/fixed/float conversions: `x * 1.0` (real-typed f64).
    /// `real(x)` is a value conversion (LRM 8.6) — integer bits do
    /// NOT pass through unchanged; a bit-identical passthrough made
    /// `RETURN conv_float(real(arg))` call itself with the same
    /// integer and recurse forever.
    fn real_convert_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        match (fname, args.len()) {
            ("to_real" | "real" | "to_ufixed" | "to_sfixed" | "to_float", n) if n > 0 => {
                Some(as_real(args[0].clone()))
            }
            ("resize", 3) => Some(as_real(args[0].clone())),
            _ => None,
        }
    }

    /// Vector resize/convert forms with an explicit target width.
    fn resize_call(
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
                Expr::Sel { .. } => self.sel_field_signed(&args[0]).unwrap_or(true),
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

    /// The signedness of a record-field select argument (`r.field`,
    /// optionally sliced): the innermost `Sel` directly over a record `Sig`
    /// identifies the field by its exact bit window (fields are packed
    /// first-declared = MSB, matching `record_field_offset`); the field's
    /// declared signedness answers. `None` when the base is not a record
    /// signal or the window does not match a field — the caller falls back.
    fn sel_field_signed(&self, e: &Expr) -> Option<bool> {
        // Walk the Sel chain down to its record `Sig` base: `r.f(0 TO n)`
        // lowers to a slice Sel over the field-select Sel, and the FIELD
        // is identified by the innermost Sel's exact bit window.
        let mut cur = e;
        loop {
            let Expr::Sel { e: base, msb, lsb } = cur else {
                return None;
            };
            if let Expr::Sig(s) = &**base {
                let tn = self.sig_rec.get(s)?;
                let TypeInfo::Record { fields, .. } = self.types.get(tn)? else {
                    return None;
                };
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
                return None;
            }
            cur = base;
        }
    }

    /// `resize(x, w)` — signedness inherited from the operand — and
    /// `signed(x)`, which keeps the bits but marks signed semantics.
    fn resize_signed_call(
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
    fn type_convert_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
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

    /// Operator-symbol call: `"<"(a, b)`, `"+"(x, y)`.
    fn operator_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        let op = vhdl_binop(fname.trim_matches('"'))?;
        if args.len() != 2 {
            return None;
        }
        Some(self.mark_signed_compare(op, args[0].clone(), args[1].clone()))
    }

    /// Unary operator-designator call with one argument (`"ABS"(Z)`,
    /// `"-"(Z)`): the operator symbol is itself a function designator
    /// (LRM 1076 §4.5.2), so a record-typed operand must resolve the
    /// user's overload exactly like the prefix form (`abs Z`) — the
    /// quoted name never matches a flat-pool entry, and the fallback
    /// would run the predefined op over the packed record bits. Only a
    /// resolved overload diverts; anything else keeps the existing
    /// lowering (the arity-2 binary form is `operator_call`'s).
    fn unary_op_call(
        &mut self,
        fname: &str,
        args: &[Expr],
        arg_nodes: &[SyntaxNode],
    ) -> Option<Expr> {
        if args.len() != 1 || arg_nodes.len() != 1 {
            return None;
        }
        let op = fname.trim_matches('"');
        vhdl_unop(op)?;
        if let Some(cname) = self.record_unary_op_call_name(op, &arg_nodes[0]) {
            return Some(Expr::Call {
                name: cname,
                args: args.to_vec(),
                shapes: Vec::new(),
            });
        }
        // No lowering-time overload match — e.g. the matching body lowers
        // later in the same package (ieee.math_complex's
        // COMPLEX_TO_POLAR calls "ABS" five lines before ABS's body
        // lowers), so only bodiless spec stubs are in the candidate table.
        // An operator designator is itself a function designator (LRM
        // 1076 §4.5.2): emit the bare runtime call and let the flattened
        // pool dispatch — its stub rules keep a real body ahead of a spec
        // stub, and same-width overloads resolve in declaration order.
        // Only when some visible function carries the name; otherwise the
        // quoted name keeps its existing (predefined/fallback) lowering.
        if self.has_visible_fn(op) || self.funcs_ce.contains_key(op) {
            return Some(Expr::Call {
                name: op.to_string(),
                args: args.to_vec(),
                shapes: Vec::new(),
            });
        }
        None
    }

    /// Alias to a subprogram: `alias a is f[...];` — calls to `a(...)`
    /// become calls to the target `f(...)`.
    fn alias_call(&mut self, fname: &str, args: &[Expr], arg_nodes: &[SyntaxNode]) -> Option<Expr> {
        if !self
            .aliases
            .get(fname)
            .is_some_and(|a| matches!(a, Expr::Call { .. }))
        {
            return None;
        }
        let target = match expect_invariant!(
            self.aliases.get(fname),
            "arm guard checked that this alias is a Call"
        ) {
            Expr::Call { name: target, .. } => target.clone(),
            _ => unreachable!(),
        };
        let key = self.resolved_fn_key(&target);
        let shapes = self.call_shape_binds(&key, args, arg_nodes);
        Some(Expr::Call {
            name: key,
            args: args.to_vec(),
            shapes,
        })
    }

    /// Every other name: a runtime call with the resolved shape binds.
    /// Named associations (`f(pc => 1)`) bind by formal name first — the
    /// parser's flat argument tokens would otherwise bind the actual
    /// positionally — and fall back positionally when the callee is
    /// unknown or a formal cannot be resolved.
    fn plain_call(
        &mut self,
        fname: String,
        args: Vec<Expr>,
        arg_nodes: &[SyntaxNode],
        named: &NamedArgs,
    ) -> Expr {
        // The emitted name must match the callee's flat-pool entry:
        // unit-local functions register under their unit-qualified key
        // (see `unit_fn_key`), everything else stays bare.
        let key = self.resolved_fn_key(&fname);
        if let Some((ordered, nodes)) = self.order_named_call_args(&key, &args, arg_nodes, named) {
            let shapes = self.call_shape_binds_opt(&key, &ordered, &nodes);
            return Expr::Call {
                name: key,
                args: ordered,
                shapes,
            };
        }
        let shapes = self.call_shape_binds(&key, &args, arg_nodes);
        Expr::Call {
            name: key,
            args,
            shapes,
        }
    }
}
