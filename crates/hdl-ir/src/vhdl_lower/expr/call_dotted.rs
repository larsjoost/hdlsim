//! VHDL call lowering, dotted-callee half: const-rooted selected chains
//! (`c.a(i)`), `.all(i)` derefs, dotted record/package callees and field
//! index windows, package-scope merges, and protected-object method
//! calls. Split out of `call.rs` to keep the module at its standards
//! baseline; same `Lower` impl block, `pub(super)`/`pub(in crate::vhdl_lower)`
//! visibility as the parent.

use super::*;

impl<'a> Lower<'a> {
    /// `c_vec(0).f(0)` — a selected-name chain as the callee: the parser
    /// folds the prefix into one dotted Name, so only the call path sees
    /// it. Route const-rooted chains through the chain walker (it rejects
    /// function roots), which interleaves field and index segments over
    /// the constant's flat value — the same expression the runtime and
    /// const-eval already fold. Signal/alias roots keep their existing
    /// per-shape handling below.
    pub(super) fn const_chain_call(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        name: &str,
    ) -> Option<Expr> {
        if !name.contains('.') {
            return None;
        }
        let root = name
            .split(['.', '('])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if root.is_empty() || !self.consts.contains_key(&root) || self.has_visible_fn(&root) {
            return None;
        }
        self.lower_selected_chain(e, env)
    }

    /// `.all(i)` dereference of an access-to-array: `L.all(i)` -> L(i).
    pub(super) fn all_deref_index(&self, name: &str, fname: &str, args: &[Expr]) -> Option<Expr> {
        if fname != "all"
            || name.len() <= 4
            || name.as_bytes()[name.len() - 4] != b'.'
            || args.is_empty()
        {
            return None;
        }
        let prefix = &name[..name.len() - 4];
        let id = self.sig_id(prefix)?;
        Some(Expr::Idx {
            e: Box::new(Expr::Sig(id)),
            i: Box::new(args[0].clone()),
        })
    }

    /// A record/array-typed constant element read routes through
    /// `lower_const_array_index` below (`$const_idx` over the literal —
    /// the const-eval cannot see a materialized hidden signal).
    pub(super) fn base_signal_id(&self, name: &str, fname: &str) -> Option<SigId> {
        self.sig_id(name).or_else(|| match self.aliases.get(fname) {
            Some(Expr::Sig(id)) => Some(*id),
            _ => None,
        })
    }

    /// Dotted callee `rec.field(args)` or `pkg_var.method(args)`: if the
    /// base names a signal/record or a package-level signal, this is a
    /// method call — lower as a plain call of the field name.
    pub(super) fn dotted_callee_call(
        &mut self,
        name: &str,
        fname: &str,
        args: &[Expr],
    ) -> Option<Expr> {
        let base = name.split('.').next().unwrap_or(name);
        // `rec.field(i)` where `field` is an array-typed field of a
        // record signal: index the field's slice. Emitting the method
        // call fallback here would call a function named after the
        // field (→ X at runtime) and drop the select entirely.
        if args.len() == 1 {
            if let Some(ex) = self.dotted_field_index(name, &args[0]) {
                return Some(ex);
            }
        }
        if self.sig_id(base).is_some()
            || self.pkg_sig_types.contains_key(&base.to_ascii_lowercase())
        {
            return Some(Expr::Call {
                name: fname.to_string(),
                args: args.to_vec(),
                shapes: Vec::new(),
            });
        }
        None
    }

    /// `rec.f1.f2(i)` on a record-typed signal: walk the dotted field
    /// path, narrowing each segment to its field's slice of the flat
    /// record vector (first field = MSB), then index the final field's
    /// span. `None` falls through to the method-call fallback.
    pub(super) fn dotted_field_index(&self, path: &str, k: &Expr) -> Option<Expr> {
        let mut segs = path.split('.');
        let base = segs.next()?;
        let id = self.sig_id(base)?;
        let mut cur = Expr::Sig(id);
        let mut tn = self.sig_rec.get(&id).cloned()?;
        let path_segs: Vec<&str> = segs.collect();
        if path_segs.is_empty() {
            return None;
        }
        let last = path_segs.len() - 1;
        for (pos, seg) in path_segs.iter().enumerate() {
            let fl = seg.to_ascii_lowercase();
            let Some(TypeInfo::Record { fields, .. }) = self.types.get(&tn) else {
                return None;
            };
            let total: usize = fields.iter().map(|f| f.1).sum();
            let mut run = 0usize;
            let mut hit: Option<(usize, usize, usize)> = None;
            for (idx, (fn_, w, _)) in fields.iter().enumerate() {
                let lsb = total - run - w;
                run += w;
                if fn_.to_ascii_lowercase() == fl {
                    hit = Some((idx, lsb, *w));
                    break;
                }
            }
            let (idx, lsb, w) = hit?;
            let sel = Expr::Sel {
                e: Box::new(cur),
                msb: Box::new(Expr::Lit(Value::from_u64(32, (lsb + w - 1) as u64))),
                lsb: Box::new(Expr::Lit(Value::from_u64(32, lsb as u64))),
            };
            if pos == last {
                return self.field_elem_expr(sel, &tn, idx, &fl, w, k);
            }
            cur = sel;
            tn = self.rec_field_ty.get(&(tn.clone(), fl.clone()))?.clone();
        }
        None
    }

    /// Value-bit addressing of element `k` within field `idx`'s span
    /// (`[lsb, lsb+w)` of the flat record vector). A raw `Idx` is exact
    /// for a descending field from 0 with 1-bit elements; anything else
    /// remaps through the field's recorded shape, same convention as
    /// `elem_sel` on a plain signal (first declared field is the record's
    /// MSB, so ascending fields address mirrored).
    pub(super) fn field_elem_expr(
        &self,
        sel: Expr,
        tn: &str,
        idx: usize,
        fname: &str,
        fw: usize,
        k: &Expr,
    ) -> Option<Expr> {
        let asc = match self.types.get(tn) {
            Some(TypeInfo::Record { field_asc, .. }) => field_asc.get(idx).copied().flatten(),
            _ => None,
        };
        let key = (tn.to_string(), fname.to_string());
        let ew = self
            .rec_field_ty
            .get(&key)
            .and_then(|t| self.array_elem_width(t))
            .unwrap_or(1)
            .max(1) as u64;
        let (flo, _) = self
            .rec_field_dims
            .get(&key)
            .and_then(|d| d.first().copied())
            .unwrap_or((0, fw));
        // The kernel's values are unsigned: a negative field base rebases
        // by ADDING its magnitude, not subtracting a wrap-cast literal.
        let (rb_op, rb_bound) = if flo < 0 {
            (BinOp::Add, flo.unsigned_abs())
        } else {
            (BinOp::Sub, flo as u64)
        };
        if !asc.unwrap_or(false) && flo == 0 && ew == 1 {
            return Some(Expr::Idx {
                e: Box::new(sel),
                i: Box::new(k.clone()),
            });
        }
        let off = || Expr::Bin {
            op: rb_op,
            l: Box::new(k.clone()),
            r: Box::new(Expr::Lit(Value::from_u64(32, rb_bound))),
        };
        let (msb, flsb) =
            super::part_sel::field_elem_window(off(), off(), fw as u64, ew, asc.unwrap_or(false));
        Some(Expr::Sel {
            e: Box::new(sel),
            msb: Box::new(msb),
            lsb: Box::new(flsb),
        })
    }

    /// Fully-qualified call `work.pkg.f(...)` with no `use` clause for pkg:
    /// pull the package's subprogram into scope so the call resolves (and
    /// can be const-evaluated in a constant initializer).
    pub(super) fn merge_pkg_scope(&mut self, name: &str, fname: &str) {
        if self.has_visible_fn(fname) || !name.contains('.') {
            return;
        }
        let parts: Vec<&str> = name.split('.').collect();
        if parts.len() < 3 {
            return;
        }
        let unit = parts[parts.len() - 2].to_ascii_lowercase();
        if let Some(p) = self.pkgs.get(&unit).cloned() {
            self.merge_package(&p, Some(fname), false);
        }
    }

    /// `obj.m(args)` on a protected-type object → `$method::t::m(obj, …)`.
    /// `None` falls through to the remaining routes.
    pub(super) fn prot_member_call(&mut self, name: &str, args: &[Expr]) -> Option<Expr> {
        let dot = name.find('.')?;
        let (base, m) = (&name[..dot], name[dot + 1..].to_ascii_lowercase());
        if let Some(id) = self.sig_id(base) {
            let t = self.sig_prot.get(&id).cloned()?;
            let is_method = self
                .prot_types
                .get(&t)
                .is_some_and(|p| p.methods.contains(&m));
            if is_method {
                let mut args2 = vec![Expr::Sig(id)];
                args2.extend(args.iter().cloned());
                return Some(Expr::Call {
                    name: format!("$method::{}::{}", t, m),
                    args: args2,
                    shapes: Vec::new(),
                });
            }
            // Unknown member on a protected object — or any member of
            // a protected type from a use'd package: placeholder.
            return Some(Expr::Lit(Value::x(32)));
        }
        if let Some(tn) = self.pkg_sig_types.get(base) {
            // Package-level shared variable of protected type: placeholder.
            return matches!(self.types.get(tn), Some(TypeInfo::Handle))
                .then(|| Expr::Lit(Value::x(32)));
        }
        let t = self.prot_body_ctx.clone()?;
        // `st.field(args)` rooted at a protected-type state variable:
        // placeholder (not simulated).
        self.prot_types
            .get(&t)
            .is_some_and(|pt| {
                pt.fields
                    .iter()
                    .any(|(n, _, _, _)| n.eq_ignore_ascii_case(base))
            })
            .then(|| Expr::Lit(Value::x(32)))
    }

    /// Bare `m(args)` inside a protected-type body → self-call on `$this`.
    pub(super) fn prot_self_call(&mut self, fname: &str, args: &[Expr]) -> Option<Expr> {
        let t = self.prot_body_ctx.clone()?;
        if !self
            .prot_types
            .get(&t)
            .is_some_and(|p| p.methods.iter().any(|m| m == fname))
        {
            return None;
        }
        let mut args2 = vec![Expr::Call {
            name: crate::internal_names::FUNC_THIS.into(),
            args: vec![],
            shapes: Vec::new(),
        }];
        args2.extend(args.iter().cloned());
        Some(Expr::Call {
            name: format!("$method::{}::{}", t, fname),
            args: args2,
            shapes: Vec::new(),
        })
    }
}
