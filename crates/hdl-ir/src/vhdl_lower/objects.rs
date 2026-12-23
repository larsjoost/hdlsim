//! Object naming: signal/object id resolution, record-field offsets and
//! real-typed ranges, hidden-constant materialization, and the tiny
//! const-eval wrappers. Selected-name chains live in `chains`.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

use super::*;

impl<'a> Lower<'a> {
    /// Hidden signal for an array-typed constant: a memory of per-element
    /// width holding the flat value.
    fn materialize_const_array(
        &mut self,
        module: &mut ModuleIr,
        hidden: &str,
        val: Value,
        ti: TypeInfo,
    ) {
        let TypeInfo::Array {
            elem,
            depth,
            dims,
            elem_name,
            ..
        } = ti
        else {
            return;
        };
        // An unconstrained array type carries its declaration
        // depth (1 for `array (natural range <>)`); the folded
        // VALUE knows the real element count — derive the depth
        // from the value so `c(i)` for every folded element
        // resolves (a 1-word memory X-fills the rest).
        let elem = elem.max(1);
        let depth = if dims.is_empty() && depth <= 1 {
            (val.width() / elem).max(1)
        } else {
            depth.max(1)
        };
        let id = module.signals.len() as SigId;
        module.signals.push(SignalIr {
            name: hidden.to_string(),
            width: elem,
            kind: SigKind::Wire,
            init: Some(val),
            mem: Some(depth),
            signed: false,
            origin: crate::ir::SignalOrigin::ConstMemory,
            res_fn: None,
            dims: Vec::new(),
        });
        self.names.insert(hidden.to_string(), id);
        self.mems.insert(id, depth);
        self.sig_width.insert(id, elem);
        if !dims.is_empty() {
            self.sig_dims.insert(id, dims);
        }
        if let Some(en) = elem_name {
            if let Some(en) = self.as_elem_record_merged(&en) {
                self.sig_elem_rec.insert(id, en);
            }
        }
    }

    /// Materialize a record/array-typed constant as a hidden signal holding
    /// its value, so runtime selection works: `c(i)`, `c(i).field`, `c.field`
    /// on a constant lower to Idx/Sel over `__const_<name>`.
    pub(super) fn materialize_const(&mut self, module: &mut ModuleIr, d: &SyntaxNode) {
        let kids = real_children(d);
        let Some(colon) = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")
        else {
            return;
        };
        let names: Vec<String> = kids[..colon]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k).to_ascii_lowercase())
            .collect();
        for n in names {
            // gen_path-aware: each generate iteration materializes its own
            // slot (a shared `__const_<n>` would freeze iteration 0's value
            // for the rest) — see `hidden_const_name`.
            let hidden = self.hidden_const_name(&n);
            if self.names.contains_key(&hidden) {
                continue;
            }
            let Some(tn) = self.const_types.get(&n).cloned() else {
                continue;
            };
            let Some(ti) = self
                .resolve_type_base(&tn)
                .or_else(|| self.types.get(&tn).cloned())
            else {
                continue;
            };
            let Some(val) = self.consts.get(&n).cloned() else {
                continue;
            };
            match ti {
                ti @ TypeInfo::Array { .. } => {
                    self.materialize_const_array(module, &hidden, val, ti);
                }
                TypeInfo::Record { .. } => {
                    self.materialize_const_record(module, &hidden, val, &tn, &n);
                }
                _ => {}
            }
        }
    }

    /// Hidden signal for a record-typed constant: width is the summed
    /// field width, the record type is remembered for field selects, and
    /// the real-typed leaf ranges are registered for wave display.
    fn materialize_const_record(
        &mut self,
        module: &mut ModuleIr,
        hidden: &str,
        val: Value,
        tn: &str,
        orig_name: &str,
    ) {
        let Some(TypeInfo::Record { fields, .. }) = self
            .resolve_type_base(tn)
            .filter(|t| matches!(t, TypeInfo::Record { .. }))
        else {
            return;
        };
        let width = self
            .const_rec_layout
            .get(orig_name)
            .map(|f| f.iter().map(|x| x.2).sum::<usize>())
            .unwrap_or_else(|| fields.iter().map(|f| f.1).sum::<usize>())
            .max(1);
        let id = module.signals.len() as SigId;
        module.signals.push(SignalIr {
            name: hidden.to_string(),
            width,
            kind: SigKind::Wire,
            init: Some(val),
            mem: None,
            signed: false,
            origin: crate::ir::SignalOrigin::ConstMemory,
            res_fn: None,
            dims: Vec::new(),
        });
        self.names.insert(hidden.to_string(), id);
        self.sig_width.insert(id, width);
        self.sig_rec.insert(id, tn.to_string());
        module
            .real_ranges
            .insert(hidden.to_string(), self.record_real_ranges(tn));
    }

    /// Emit the t=0 init process for runtime-slot constants
    /// (`const_bind_runtime`): one `Stmt::Assign` per pending slot, run
    /// once at simulation start so the design-function-call initializers
    /// evaluate in the kernel (which runs subprogram bodies at runtime,
    /// unlike the lowerer's const-eval). Inserted at the FRONT of the
    /// process list: the constants must settle in the first delta, before
    /// other t=0 processes read them.
    pub(in crate::vhdl_lower) fn flush_runtime_const_inits(&mut self, module: &mut ModuleIr) {
        if self.pending_runtime_const_inits.is_empty() {
            return;
        }
        let inits = std::mem::take(&mut self.pending_runtime_const_inits);
        let body = Stmt::Block(
            inits
                .into_iter()
                .map(|(id, e)| Stmt::Assign {
                    lhs: Expr::Sig(id),
                    rhs: e,
                    nba: false,
                })
                .collect(),
        );
        module.processes.insert(
            0,
            ProcessIr {
                kind: ProcKind::Initial,
                sens: Sens::List(Vec::new()),
                body,
                origin: "constant initializers".to_string(),
                gen_scope: String::new(),
                initial: true,
                label: String::new(),
            },
        );
    }

    /// `c(i)` / `c(i, j)` where `c` is an array- or vector-typed constant
    /// (e.g. a function-local constant, which cannot be a module signal
    /// because function bodies lower in slot space): lower to a `$const_idx`
    /// system call over the literal value — args are [flat value, flat
    /// index, element width]. The flat index is MSB-first (element 0 = most
    /// significant element), the one mapping both the const-eval and the
    /// runtime evaluate; a materialized hidden signal is invisible to the
    /// const-eval, so constant initializers must take this route.
    pub(super) fn lower_const_array_index(&mut self, fname: &str, args: &[Expr]) -> Option<Expr> {
        let tn = self.const_types.get(fname)?.clone();
        let val = self.consts.get(fname)?.clone();
        let ew = self.const_elem_width(&tn)?;
        let flat = self.flat_const_index(fname, &tn, args, val.width(), ew)?;
        // An element of an array-of-integers constant IS an integer: mark it
        // so the runtime overload picker can type-match the actual
        // (`arg_hint` reads the `Signed` marker, bit-identical in eval).
        // Without it, same-width overloads from other packages — an
        // unconstrained `std_ulogic_vector` formal also resolves to 32 —
        // absorb the call by registration order and `to_string(int_elem)`
        // binds the bit-rendering overload.
        let int_elem = match self.resolve_type_base(&tn) {
            Some(TypeInfo::Array {
                elem_name: Some(en),
                ..
            }) => matches!(self.types.get(en.as_str()), Some(TypeInfo::Integer { .. })),
            _ => false,
        };
        // An element of an array-of-real constant is an f64 bit pattern:
        // mark the blob real so `$const_idx`'s 64-bit slices decode as
        // IEEE-754 (`LOG`'s 129-entry LOGF_HEAD table read ln(2) as
        // 2.2e18 otherwise).
        let mut val = val;
        let real_elem = match self.resolve_type_base(&tn) {
            Some(TypeInfo::Array {
                elem_name: Some(en),
                ..
            }) => matches!(self.types.get(en.as_str()), Some(TypeInfo::Real)),
            _ => false,
        };
        if real_elem {
            val.real = true;
        }
        let elem = Expr::Call {
            name: crate::internal_names::FUNC_CONST_IDX.into(),
            args: vec![
                Expr::Lit(val),
                flat,
                Expr::Lit(Value::from_u64(32, ew as u64)),
            ],
            shapes: Vec::new(),
        };
        Some(if int_elem {
            Expr::Signed(Box::new(elem))
        } else {
            elem
        })
    }

    /// Element width in bits of constant `fname`'s array-like type:
    /// `TypeInfo::Array` carries it, the vector type marks resolve through
    /// `array_elem_width` (1-bit elements unless `string`).
    pub(super) fn const_elem_width(&self, tn: &str) -> Option<usize> {
        match self.resolve_type_base(tn)? {
            TypeInfo::Array { elem, .. } => Some(elem),
            TypeInfo::Vector { .. } => Some(self.array_elem_width(tn).unwrap_or(1)),
            _ => None,
        }
    }

    /// Per-dim `(low, size, ascending)` of constant `fname`: the object
    /// constraint's shape (`obj_dims`/`obj_asc`) when recorded, else the
    /// type's dims (flat descending default), else the value's single dim.
    fn const_dims_meta(
        &self,
        fname: &str,
        tn: &str,
        bits: usize,
        ew: usize,
    ) -> Vec<(i64, usize, bool)> {
        let dirs = self.obj_asc.get(fname).cloned();
        let dims = self
            .obj_dims
            .get(fname)
            .cloned()
            .or_else(|| match self.types.get(tn) {
                Some(TypeInfo::Array { dims, .. }) => Some(dims.clone()),
                _ => None,
            })
            .unwrap_or_else(|| {
                // Unrecorded shape: the element count comes from the packed
                // width; a `string` (8-bit elements) defaults to the LRM
                // `1 TO n` range, everything else to the flat 0-based
                // mapping.
                let lo = if ew == 8 { 1 } else { 0 };
                vec![(lo, (bits / ew.max(1)).max(1))]
            });
        dims.into_iter()
            .enumerate()
            .map(|(d, (lo, n))| {
                // Unrecorded directions keep the flat direct mapping (the
                // pre-dims behavior): only a recorded descending constraint
                // flips the index.
                let asc = dirs
                    .as_ref()
                    .and_then(|v| v.get(d))
                    .copied()
                    .unwrap_or(true);
                (lo, n, asc)
            })
            .collect()
    }

    /// Flat MSB-first index over the constant's dims for the given index
    /// args. An ascending dim addresses directly from its low bound; a
    /// descending dim's flat position flips against its size. A shape/arg
    /// mismatch falls back to the first arg (the pre-dims behavior).
    fn flat_const_index(
        &self,
        fname: &str,
        tn: &str,
        args: &[Expr],
        bits: usize,
        ew: usize,
    ) -> Option<Expr> {
        let dims = self.const_dims_meta(fname, tn, bits, ew);
        if dims.is_empty() || dims.len() != args.len() {
            return args.first().cloned();
        }
        let mut flat: Option<Expr> = None;
        for (arg, (lo, n, asc)) in args.iter().zip(dims.iter()) {
            let off = Expr::Bin {
                op: BinOp::Sub,
                l: Box::new(arg.clone()),
                r: Box::new(Expr::Lit(Value::from_u64(32, (*lo).max(0) as u64))),
            };
            let e = if *asc {
                off
            } else {
                Expr::Bin {
                    op: BinOp::Sub,
                    l: Box::new(Expr::Lit(Value::from_u64(
                        32,
                        (*n as i64 - 1).max(0) as u64,
                    ))),
                    r: Box::new(off),
                }
            };
            flat = Some(match flat {
                None => e,
                Some(f) => Expr::Bin {
                    op: BinOp::Add,
                    l: Box::new(Expr::Bin {
                        op: BinOp::Mul,
                        l: Box::new(f),
                        r: Box::new(Expr::Lit(Value::from_u64(32, *n as u64))),
                    }),
                    r: Box::new(e),
                },
            });
        }
        flat
    }

    pub(super) fn sig_id(&self, name: &str) -> Option<SigId> {
        // Innermost scope first: the current map, then enclosing scopes
        // (blocks, subprograms) innermost-out — VHDL visibility (LRM 10.2).
        // VHDL is case-insensitive: fall back to a case-insensitive scan
        // (`delay` must find a parameter declared as `Delay`).
        if let Some(id) = self.names.get(name).copied() {
            return Some(id);
        }
        if let Some((_, id)) = self
            .names
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
        {
            return Some(*id);
        }
        for scope in self.names_stack.iter().rev() {
            if let Some(id) = scope.get(name).copied() {
                return Some(id);
            }
            if let Some((_, id)) = scope.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
                return Some(*id);
            }
        }
        None
    }

    /// Resolve a name to a flat signal id, falling back to the hidden signal
    /// a materialized constant lowers to (`c_arr` → `__const_c_arr`): array
    /// attributes on constants (`c'range`, `c'length`) index that signal.
    pub(super) fn object_id(&self, name: &str) -> Option<SigId> {
        self.sig_id(name).or_else(|| {
            self.names
                .get(&format!(
                    "{}{}",
                    crate::internal_names::CONST_MEM_PREFIX,
                    name.to_ascii_lowercase()
                ))
                .copied()
        })
    }

    /// Shape bind `(lo, asc)` of a folded constant actual: the recorded
    /// decl-constraint shape (`obj_dims`/`obj_asc`) under the actual
    /// node's bare name. A `signed(18 downto 0)` constant folded to a
    /// literal and bound as the generic (0, ascending) convention would
    /// mis-address every element in the callee. `None` for unrecorded
    /// names (true literals, concats).
    pub(super) fn const_actual_shape(&self, node: Option<&SyntaxNode>) -> Option<(Expr, Expr)> {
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

    /// `'range`/`'reverse_range` bounds of a constant/generic from its
    /// recorded decl-constraint shape (`obj_dims`/`obj_asc`, keyed by the
    /// lowercased object name). Vector-typed constants are not
    /// materialized as hidden signals, so the id-keyed lookups miss them —
    /// `'range` must still yield the subtype's discrete range, in the
    /// subtype's own direction (`'range` of a descending subtype is a
    /// downto range; `reverse` flips it). `dim_idx` is the 0-based
    /// dimension.
    pub(super) fn const_obj_range_bounds(
        &self,
        bn: &str,
        reverse: bool,
        dim_idx: usize,
    ) -> Option<(Expr, Expr, bool)> {
        let blc = bn.to_ascii_lowercase();
        let &(lo, n) = self.obj_dims.get(&blc)?.get(dim_idx)?;
        let hi = lo + n as i64 - 1;
        let asc = self
            .obj_asc
            .get(&blc)
            .and_then(|v| v.get(dim_idx).copied())
            .unwrap_or(false);
        let dt = asc == reverse;
        let (a, b) = if dt { (hi, lo) } else { (lo, hi) };
        Some((
            Expr::Lit(Value::from_u64(32, a as u64)),
            Expr::Lit(Value::from_u64(32, b as u64)),
            dt,
        ))
    }

    /// std_logic_arith comparison class of a declared object from its type
    /// mark: `unsigned`/`signed` are the array classes whose mixed
    /// comparisons with integers wrap the integer operand to the array's
    /// length; integer scalars are the wrapped side. Derived subtypes
    /// classify as [`ObjClass::Other`] (conservative: the extend-to-wider
    /// comparison stays).
    pub(super) fn obj_class_of_type(&self, tn: &str) -> ObjClass {
        match tn {
            "unsigned" | "signed" => ObjClass::Arith,
            _ => match self.types.get(tn) {
                Some(TypeInfo::Integer { .. }) => ObjClass::Integer,
                _ => ObjClass::Other,
            },
        }
    }

    /// Xilinx implicit globals (`GSR`/`GRESTORE`/`GTS` from the auto-instantiated
    /// `glbl` primitive, referenced bare in unisim VHDL): materialize a
    /// per-module 1-bit signal on first reference. Caller must have armed
    /// `extra_base` (== `module.signals.len()`) for the current phase.
    pub(super) fn ensure_global_sig(&mut self, name: &str) -> SigId {
        if let Some(id) = self.sig_id(name) {
            return id;
        }
        let id = (self.extra_base + self.extra_signals.len()) as SigId;
        self.extra_signals.push(SignalIr {
            name: name.to_string(),
            width: 1,
            kind: SigKind::Wire,
            init: None,
            mem: None,
            signed: false,
            origin: crate::ir::SignalOrigin::Normal,
            res_fn: None,
            dims: Vec::new(),
        });
        self.sig_width.insert(id, 1);
        self.sig_signed.insert(id, false);
        self.names.insert(name.to_string(), id);
        id
    }

    /// Const-eval in the lowerer's constant scope, with visible package
    /// function bodies (for calls in constant initializers).
    pub(super) fn ce(&self, e: &Expr) -> Option<Value> {
        const_eval_f_with_pkgs(e, &self.consts, &self.funcs, &self.funcs_ce)
    }

    /// Const-eval against an explicit env (loop vars, generics) plus package
    /// function bodies.
    pub(super) fn ce_env(&self, e: &Expr, env: &HashMap<String, Value>) -> Option<Value> {
        const_eval_f_with_pkgs(e, env, &self.funcs, &self.funcs_ce)
    }

    // ---- entities / architectures ---------------------------------------------
}
