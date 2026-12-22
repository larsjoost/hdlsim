//! Package-item and protected-type object name resolution: `pkg.item`
//! selected names (constants, parameterless functions, package-level
//! signals), bare physical unit literals, and the protected-type member/
//! placeholder forms. Split out of `name.rs` to keep every file at its
//! standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// `obj.m` / `obj.field` member select on a protected-type object.
    /// `None` falls through to the remaining interpretations.
    ///
    /// 2-part `pkg.item` and 3+ part `lib.pkg.item` selected names:
    /// resolve the item inside the named package.
    pub(super) fn pkg_item_select(&mut self, name: &str) -> Option<Expr> {
        let parts: Vec<&str> = name.split('.').collect();
        if parts.len() < 2 {
            return None;
        }
        let pkg = if parts.len() >= 3 {
            parts[parts.len() - 2].to_ascii_lowercase()
        } else {
            parts[0].to_ascii_lowercase()
        };
        let item = parts[parts.len() - 1].to_ascii_lowercase();
        if let Some(p) = self.pkgs.get(&pkg).cloned() {
            if let Some(ex) = self.pkg_item_expr(p, &pkg, &item) {
                return Some(ex);
            }
        }
        // A package used as a value (package actual in a generic
        // map: `generic map (P => work.my_pkg)`) — inert placeholder.
        self.pkgs
            .contains_key(&item)
            .then(|| Expr::Lit(Value::x(32)))
    }

    /// One item of a resolved package: constant, parameterless function,
    /// type (placeholder), or package-level signal materialized under the
    /// qualified name (`Manager.Cyc`, `Subordinate.Adr`) so two instances
    /// of the same generic package stay distinct. `None` when the item
    /// matches nothing.
    fn pkg_item_expr(&mut self, p: Rc<PackageIr>, pkg: &str, item: &str) -> Option<Expr> {
        if let Some((_, v)) = p.consts.iter().find(|(n, _)| *n == item) {
            return Some(Expr::Lit(v.clone()));
        }
        if let Some(f) = p
            .functions
            .iter()
            .find(|f| f.name.to_ascii_lowercase() == item)
        {
            return Some(Expr::Call {
                name: f.name.clone(),
                args: vec![Expr::Lit(Value::x(32)); f.args.len()],
                shapes: Vec::new(),
            });
        }
        if p.types.iter().any(|(n, _)| *n == item) {
            return Some(Expr::Lit(Value::x(32)));
        }
        let tn = p
            .sig_types
            .iter()
            .find(|(n, _)| *n == item)
            .map(|(_, tn)| tn.clone())?;
        let w = p
            .sig_widths
            .iter()
            .find(|(n, _)| *n == item)
            .map(|(_, w)| *w)
            .unwrap_or(0)
            .max(match self.types.get(&tn) {
                Some(TypeInfo::Vector { .. }) => {
                    self.type_widths.get(&tn).copied().unwrap_or(1).max(1)
                }
                Some(TypeInfo::Record { fields, .. }) => {
                    fields.iter().map(|f| f.1).sum::<usize>().max(1)
                }
                _ => 1,
            });
        let qname = format!("{pkg}.{item}");
        let id = self.ensure_global_sig(&qname);
        self.sig_width.insert(id, w);
        if let Some(rn) = self.as_record(&tn) {
            self.sig_rec.insert(id, rn);
        }
        Some(Expr::Sig(id))
    }

    /// Bare physical unit name (`ns`, `ps`, …) as a literal of one
    /// unit, in femtoseconds; user-declared units (`mm`, `cm`,
    /// `angstrom`, ...) in base units.
    pub(super) fn unit_literal(&self, key: &str) -> Option<Expr> {
        if matches!(
            key,
            "fs" | "ps"
                | "ns"
                | "us"
                | "ms"
                | "sec"
                | "s"
                | "min"
                | "hr"
                | "um"
                | "hz"
                | "khz"
                | "mhz"
                | "ghz"
        ) {
            // Physical unit constants (`ns`, `ms`, ...) are values of
            // type `time` — 64-bit, else `30 ms` truncates to µs.
            return Some(Expr::Lit(Value::from_u64(64, time_unit_fs(key))));
        }
        self.phys_units
            .get(key)
            .copied()
            .map(|v| Expr::Lit(Value::from_u64(64, v)))
    }

    /// Protected/package tail of plain resolution: a bare state-variable
    /// reference inside a protected-type body, a package-level shared
    /// variable, and the protected-body catch-all placeholder.
    pub(super) fn prot_or_pkg_placeholder(&self, key: &str) -> Option<Expr> {
        // Bare state-variable reference inside a protected-type body:
        // read the field of `$this` (`$getf::t::field@lsb,w`).
        if let Some(t) = self.prot_body_ctx.clone() {
            if let Some(pt) = self.prot_types.get(&t) {
                if let Some((_, w, lsb, _)) = pt.fields.iter().find(|(n, _, _, _)| *n == key) {
                    return Some(Expr::Call {
                        name: format!("$getf::{}::{}@{},{}", t, key, lsb, w),
                        args: vec![Expr::Call {
                            name: crate::internal_names::FUNC_THIS.into(),
                            args: vec![],
                            shapes: Vec::new(),
                        }],
                        shapes: Vec::new(),
                    });
                }
            }
        }
        // Package-level shared variable read from a package-body
        // subprogram: placeholder (not simulated).
        if self.pkg_sig_types.contains_key(key) {
            return Some(Expr::Lit(Value::x(1)));
        }
        // Inside a protected-type body, unresolved names are common
        // (conversions to the protected object, use'd package items,
        // access-type fields): placeholder, no diagnostic.
        self.prot_body_ctx
            .is_some()
            .then(|| Expr::Lit(Value::x(32)))
    }
}
