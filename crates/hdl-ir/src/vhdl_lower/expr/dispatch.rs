//! The fname dispatch tail of VHDL call lowering: after the sequential
//! early-return routes in `super::call`, the call name selects between
//! signal indexing, shift/rotate and vendor-shift folds, edge and type
//! conversions, resizes, operator-symbol calls, subprogram aliases, and
//! the plain runtime call. Family helpers mirror the original match-arm
//! order; each returns `None` when its name/arity guard does not hold,
//! reproducing the match's fall-through.

use super::*;
use crate::vhdl_lower::width::remapped_sel_bounds;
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
        // into an index of that slot. A FORMAL hides a use-clause-visible
        // homograph function (LRM 10.3): `arg(i)` inside a subprogram
        // whose formal is `arg` is the formal's indexed read even when an
        // `ARG` function is in scope (ieee.math_complex), so formals take
        // the index route regardless. Slot 0 is never in `fn_formals`.
        if let Some(base) = base_id {
            if !args.is_empty() && (!self.has_visible_fn(&fname) || self.fn_formals.contains(&base))
            {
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
        if let Some(ex) = self.int_convert_call(&fname, &args, arg_nodes) {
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
        if let Some(ex) = self.operator_call(&fname, &args, arg_nodes) {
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
            | "arccos" | "arctanh" | "floor" | "ceil" | "round" | "trunc" => 1..=1,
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
                // The fold yields a flat element POSITION; a formal's frame
                // image is canonical (element 'left at the MSB end), so the
                // position wraps in a direction-independent window — the
                // same wrap a 1-D formal's `elem_sel` produces.
                let flat = self.fold_flat_args(args, &pairs);
                let ew = self.sig_elem.get(&base).copied().unwrap_or(1).max(1) as u64;
                let (msb, lsb) = remapped_sel_bounds(
                    self.slot_width_expr(base),
                    ew,
                    0,
                    true,
                    flat.clone(),
                    flat,
                );
                return Some(Expr::Sel {
                    e: Box::new(Expr::Sig(base)),
                    msb: Box::new(msb),
                    lsb: Box::new(lsb),
                });
            }
        }
        if let Some(dims) = self.sig_dims.get(&base) {
            // Mem-backed signal: the flat fold is a raw word index.
            if dims.len() != args.len() {
                return None;
            }
            let pairs = lit_dim_pairs(dims);
            return Some(Expr::Idx {
                e: Box::new(Expr::Sig(base)),
                i: Box::new(self.fold_flat_args(args, &pairs)),
            });
        }
        self.slot_type_fold(base, args)
    }

    /// Multi-dim fold for a subprogram formal/local slot: those carry no
    /// `sig_dims` entry inside the body (slot shapes are dropped on subprogram
    /// entry), so a constrained array-typed slot folds against its declared
    /// type's dims. The fold yields a flat element POSITION, which wraps in
    /// the canonical mirrored window (element 'left at the MSB end) — the
    /// same shape the shape-bound formal arm of `flat_index_call` produces.
    fn slot_type_fold(&self, base: SigId, args: &[Expr]) -> Option<Expr> {
        let dims = self
            .sig_type
            .get(&base)
            .and_then(|tn| match self.types.get(tn) {
                Some(TypeInfo::Array { dims, .. }) if !dims.is_empty() => Some(dims.clone()),
                _ => None,
            })?;
        if dims.len() != args.len() {
            return None;
        }
        let pairs = lit_dim_pairs(&dims);
        let flat = self.fold_flat_args(args, &pairs);
        let ew = self.sig_elem.get(&base).copied().unwrap_or(1).max(1) as u64;
        let (msb, lsb) =
            remapped_sel_bounds(self.slot_width_expr(base), ew, 0, true, flat.clone(), flat);
        Some(Expr::Sel {
            e: Box::new(Expr::Sig(base)),
            msb: Box::new(msb),
            lsb: Box::new(lsb),
        })
    }

    /// The fold body shared by the static (literal) and shape-bound
    /// (hidden-slot) dimension sources: each step multiplies the
    /// accumulated flat index by this dimension's size and adds the
    /// rebased argument, yielding the flat element position.
    fn fold_flat_args(&self, args: &[Expr], pairs: &[(Expr, Expr)]) -> Expr {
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
        expect_invariant!(
            flat,
            "dims.len() == args.len() and args is non-empty, so the fold assigned flat"
        )
    }

    /// Shift/rotate function forms from std_logic_arith & co.
    fn shift_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
        let op = match fname {
            "shift_left" | "sll" | "sla" if args.len() == 2 => BinOp::Shl,
            "shift_right" if args.len() == 2 => {
                if self.expr_is_signed(&args[0]) {
                    BinOp::Sar
                } else {
                    BinOp::Shr
                }
            }
            "srl" if args.len() == 2 => BinOp::Shr,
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
        // `expr_is_signed` only sees marker expressions and per-signal
        // slots; a record-field select (`shr(l.data, 1)` — the vendor
        // idiom for dividing a fixed-point record's signed field) or a
        // `signed`-typed formal carries no marker. The declared mark
        // decides: ieee.std_logic_arith's SHR on SIGNED sign-fills, so a
        // logical fold silently flips the sign of every negative operand.
        let signed = self.expr_is_signed(&args[0]) || self.actual_type_mark(&args[0]) == "signed";
        Some(Expr::Bin {
            op: if fname == "shl" {
                BinOp::Shl
            } else if signed {
                BinOp::Sar
            } else {
                BinOp::Shr
            },
            l: Box::new(args[0].clone()),
            r: Box::new(args[1].clone()),
        })
    }

    /// Operator-symbol call: `"<"(a, b)`, `"+"(x, y)`. A record-typed
    /// operand diverts to the user's overload exactly like the infix form
    /// (`lower_bin_expr`): the named and infix forms must agree — the
    /// kernel's flat BinOp over packed record bits has no VHDL meaning.
    fn operator_call(
        &mut self,
        fname: &str,
        args: &[Expr],
        arg_nodes: &[SyntaxNode],
    ) -> Option<Expr> {
        let op_text = fname.trim_matches('"');
        let op = vhdl_binop(op_text)?;
        if args.len() != 2 {
            return None;
        }
        if arg_nodes.len() == 2 {
            if let Some(cname) =
                self.record_op_call_name(op_text, &arg_nodes[0], &arg_nodes[1], &args[0], &args[1])
            {
                let shapes = self.call_shape_binds(&cname, args, arg_nodes);
                return Some(Expr::Call {
                    name: cname,
                    args: args.to_vec(),
                    shapes,
                });
            }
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
            let shapes = self.call_shape_binds(&cname, args, arg_nodes);
            return Some(Expr::Call {
                name: cname,
                args: args.to_vec(),
                shapes,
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
            let shapes = self.call_shape_binds(op, args, arg_nodes);
            return Some(Expr::Call {
                name: op.to_string(),
                args: args.to_vec(),
                shapes,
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
        let mut key = self.resolved_fn_key(&fname);
        // Overloads differing only in return type (LRM 2.3/10.5): when the
        // context expects a specific type and exactly one bodied candidate
        // returns it, emit a specialization keyed to that candidate so
        // runtime dispatch cannot land on the wrong-return overload.
        if let Some(ety) = self.expected_ret_ty.clone() {
            if let Some((ck, cands)) = self.func_cands(&fname) {
                let matching: Vec<FuncIr> = cands
                    .iter()
                    .filter(|f| {
                        !crate::ir::is_bodiless(&f.body) && f.ret_ty.eq_ignore_ascii_case(&ety)
                    })
                    .cloned()
                    .collect();
                if matching.len() == 1 {
                    key = format!("{}#{}", ck, ety.to_ascii_lowercase());
                    self.register_ret_specialization(&ck, &matching[0], &ety);
                }
            }
        }
        if let Some((ordered, nodes)) = self.order_named_call_args(&key, &args, arg_nodes, named) {
            let shapes = self.call_shape_binds_opt(&key, &ordered, &nodes);
            self.trace_untyped_dispatch(&fname, &ordered, &nodes);
            return Expr::Call {
                name: key,
                args: ordered,
                shapes,
            };
        }
        let shapes = self.call_shape_binds(&key, &args, arg_nodes);
        let nodes: Vec<Option<SyntaxNode>> =
            (0..args.len()).map(|i| arg_nodes.get(i).cloned()).collect();
        self.trace_untyped_dispatch(&fname, &args, &nodes);
        Expr::Call {
            name: key,
            args,
            shapes,
        }
    }

    /// Register a clone of `taker` under `key#ret_ty` so runtime dispatch
    /// lands on the return-type-matching overload (LRM 2.3/10.5).
    fn register_ret_specialization(&mut self, key: &str, taker: &FuncIr, ret_ty: &str) {
        let mangled = format!("{}#{}", key, ret_ty.to_ascii_lowercase());
        let mut spec = taker.clone();
        spec.name = mangled.clone();
        self.pending_funcs.push(spec.clone());
        if !self.funcs.contains_key(&mangled) {
            self.funcs.entry(mangled.clone()).or_default().push(spec);
            let mut ce_spec = taker.clone();
            ce_spec.name = mangled.clone();
            std::rc::Rc::make_mut(&mut self.funcs_ce)
                .entry(mangled.clone())
                .or_default()
                .push(std::rc::Rc::new(ce_spec));
            self.invalidate_suspends_for(&mangled);
        }
    }
}

/// Literal `(low, size)` pairs of a recorded dimension list, for the static
/// flat folds: `lo` clamped to 0, `n` to at least 1.
fn lit_dim_pairs(dims: &[(i64, usize)]) -> Vec<(Expr, Expr)> {
    dims.iter()
        .map(|&(lo, n)| {
            (
                Expr::Lit(Value::from_u64(32, lo.max(0) as u64)),
                Expr::Lit(Value::from_u64(32, n.max(1) as u64)),
            )
        })
        .collect()
}
