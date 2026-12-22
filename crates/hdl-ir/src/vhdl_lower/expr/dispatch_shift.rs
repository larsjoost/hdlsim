//! Call-dispatch shift operators and literal-dim helpers: the VHDL and
//! vendor shift call folds and the per-dim (lo, size) → (op, lo, size)
//! literal-dim pair builder. Split out of `dispatch.rs` to keep the
//! module at its standards baseline.

use super::*;
use hdl_syntax::expect_invariant;

impl<'a> Lower<'a> {
    /// Shift/rotate function forms from std_logic_arith & co.
    pub(super) fn shift_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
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
    pub(super) fn vendor_shift_call(&self, fname: &str, args: &[Expr]) -> Option<Expr> {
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
    pub(super) fn operator_call(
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
    pub(super) fn unary_op_call(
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
    pub(super) fn alias_call(
        &mut self,
        fname: &str,
        args: &[Expr],
        arg_nodes: &[SyntaxNode],
    ) -> Option<Expr> {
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
    pub(super) fn plain_call(
        &mut self,
        span: Span,
        fname: String,
        args: Vec<Expr>,
        arg_nodes: &[SyntaxNode],
        named: &NamedArgs,
        callee_indexed: bool,
    ) -> Expr {
        // No visible declaration for the callee: LRM 10.3 makes the call
        // unresolvable — an analysis error, not a silently-unknown value
        // (which is how the vendor IS_X stall in the all-devices acceptance
        // run stayed invisible). Names the kernel resolves at runtime
        // without a visible declaration (the to_string family, endfile,
        // the system RNG, time reads, VHDL-2008 minimum/maximum) stay
        // legal; everything else must resolve through a visible subprogram.
        // Shape gaps keep the pre-guard behavior: an EMPTY designator
        // (attribute-call forms whose callee is not in the Name position —
        // `m'range(2)`) is not an LRM unknown-identifier case; an lvalue
        // context (`lhs_ctx`) means the node is an indexed chain component
        // (a record field with an index suffix), resolved by the chain
        // machinery, never a function call; a protected-type body lowers
        // unresolved names to placeholders by design (see
        // `prot_or_pkg_placeholder`), so the error must not fire inside
        // one; an alias declaration is itself a visible declaration — an
        // aliased name (declared here in `aliases` or exported by a use'd
        // package in `pkg_aliases`) is not an unknown identifier; and a
        // package-level signal or shared variable (`pkg_sig_types`) used
        // with index syntax (`shared_flag_array(i)`) is an indexed object
        // read, never a function call; and a composite callee name
        // (`callee_indexed` — `c(1).t(0)`, `min.x((0))`) is an indexed chain
        // whose last segment is a field/index component, resolved by the
        // chain machinery, never a function designator.
        if !self.lhs_ctx
            && !callee_indexed
            && !fname.is_empty()
            && self.prot_body_ctx.is_none()
            && self.func_cands(&fname).is_none()
            && !self.aliases.contains_key(&fname)
            && !self.pkg_aliases.contains(&fname)
            && !self.pkg_sig_types.contains_key(&fname)
            && !is_kernel_resolvable_call(&fname)
        {
            self.err(span, format!("unknown function '{fname}'"));
            return Expr::Lit(Value::x(32));
        }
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
    pub(super) fn register_ret_specialization(&mut self, key: &str, taker: &FuncIr, ret_ty: &str) {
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

/// Rebase op and literal `(low, size)` pairs of a recorded dimension list,
/// for the static flat folds: a negative low folds to ADD of its magnitude,
/// a non-negative one to SUB; `n` is clamped to at least 1.
pub(super) fn lit_dim_pairs(dims: &[(i64, usize)]) -> Vec<(BinOp, Expr, Expr)> {
    dims.iter()
        .map(|&(lo, n)| {
            let (op, bound) = if lo < 0 {
                (BinOp::Add, lo.unsigned_abs())
            } else {
                (BinOp::Sub, lo as u64)
            };
            (
                op,
                Expr::Lit(Value::from_u64(32, bound)),
                Expr::Lit(Value::from_u64(32, n.max(1) as u64)),
            )
        })
        .collect()
}

/// Bare designators the kernel resolves at runtime without any visible
/// declaration (eval_call's system arms), so a call to them stays legal
/// even though no subprogram candidate exists: the VHDL-2008 image
/// functions, textio endfile, the system RNG, time reads, type-mark
/// conversions the runtime casts through, and std.standard
/// minimum/maximum.
fn is_kernel_resolvable_call(name: &str) -> bool {
    matches!(
        name,
        "clog2"
            | "unsigned"
            | "signed"
            | "to_string"
            | "to_hstring"
            | "to_ostring"
            | "to_bstring"
            | "time"
            | "realtime"
            | "endfile"
            | "random"
            | "urandom"
            | "urandom_range"
            | "minimum"
            | "maximum"
    )
}
