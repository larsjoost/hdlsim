//! Alias-declaration lowering: whole-signal / constant / expression alias
//! binding, selected-subprogram aliases, and record alias typing. Split out
//! of `decls.rs` to keep every function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// `alias name is target;` — a whole-signal target is bound in `names`
    /// (so sensitivity lists etc. see it), a constant target in `consts`,
    /// anything else (slice/index select) in the expression-alias table.
    pub(in crate::vhdl_lower) fn lower_alias_decl(&mut self, d: &SyntaxNode) {
        let kids = real_children(d);
        let Some(name_pos) = kids.iter().position(|k| k.kind() == SyntaxKind::Name) else {
            return;
        };
        let name = self.text(&kids[name_pos]).to_ascii_lowercase();
        let Some(is_pos) = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "is")
        else {
            return;
        };
        let Some(target) = kids[is_pos + 1..]
            .iter()
            .find(|k| is_expr_node(k.kind()) || k.kind() == SyntaxKind::ExtName)
        else {
            return;
        };
        // External-name alias: `alias a is << signal ^.dut.s : t >>;` (also
        // with an absolute `.dut.s` path). The hierarchical target is not
        // simulated — register a placeholder so uses of the alias resolve.
        if target.kind() == SyntaxKind::ExtName {
            self.aliases.insert(name.clone(), Expr::Lit(Value::x(1)));
            return;
        }
        // Type alias: `alias ptr_t is integer_vector_ptr_t;` registers the
        // alias name as a type.
        let tname = self.kw(target);
        if let Some(ti) = self.types.get(&tname).cloned() {
            // Type alias (incl. a view name): `alias V2 is V1;` — done.
            self.types.insert(name.clone(), ti);
            return;
        }
        // Subprogram alias with a selected target:
        // `alias RISING_EDGE is STD.STANDARD.RISING_EDGE [BIT return BOOLEAN];`
        // — bind to the package's function so calls to the alias resolve.
        if self.alias_subprogram(target, &name, &tname) {
            return;
        }
        // Record alias: `alias LAW : SomeRec'subtype is sig.field;` — remember
        // the record type so `LAW.field` selects slice the aliased expression.
        let colon = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":");
        if let Some(c) = colon {
            if c > name_pos && c < is_pos {
                if let Some(tm) = kids[c + 1..is_pos]
                    .iter()
                    .find(|k| k.kind() == SyntaxKind::Name)
                {
                    let tn = self.text(tm).to_ascii_lowercase();
                    if let Some(rn) = self.as_record(&tn) {
                        self.alias_rec.insert(name.clone(), rn);
                    }
                }
            }
        }
        self.alias_bind_target(target, &name);
    }

    /// Selected-subprogram alias (`alias F is LIB.PKG.F […]`): bind the
    /// alias to the package's function so calls resolve; an unresolvable
    /// selected target gets a silent placeholder. Returns true when the
    /// alias is fully handled; a target that is not a selected name
    /// (dotted with a package) falls through to the expression binding.
    fn alias_subprogram(&mut self, target: &SyntaxNode, name: &str, tname: &str) -> bool {
        if target.kind() != SyntaxKind::Name {
            return false;
        }
        let parts: Vec<&str> = tname.split('.').collect();
        if parts.len() < 3 {
            return false;
        }
        let unit = parts[parts.len() - 2];
        let item = parts[parts.len() - 1];
        if let Some(p) = self.pkgs.get(unit) {
            if p.functions
                .iter()
                .any(|f| f.name.to_ascii_lowercase() == item)
            {
                self.aliases.insert(
                    name.to_string(),
                    Expr::Call {
                        name: item.to_string(),
                        args: Vec::new(),
                        shapes: Vec::new(),
                    },
                );
                return true;
            }
        }
        // Unresolvable selected subprogram alias: silent placeholder.
        self.aliases
            .insert(name.to_string(), Expr::Lit(Value::x(1)));
        true
    }

    /// Bind the alias to the lowered target expression: a whole signal goes
    /// into `names`, a constant literal into `consts`, and everything into
    /// the expression-alias table. No declared subtype: derive the record
    /// type from a dotted target (`alias LAW is AxiDefaults.WriteAddress;`).
    fn alias_bind_target(&mut self, target: &SyntaxNode, name: &str) {
        let e = self.lower_expr(target, &self.consts.clone());
        match &e {
            Expr::Sig(id) => {
                self.names.insert(name.to_string(), *id);
            }
            Expr::Lit(v) => {
                Rc::make_mut(&mut self.consts).insert(name.to_string(), v.clone());
            }
            _ => {}
        }
        if !self.alias_rec.contains_key(name) && matches!(target.kind(), SyntaxKind::Name) {
            let ttext = self.text(target);
            let segs: Vec<&str> = ttext.split('.').collect();
            if segs.len() >= 2 {
                let base = segs[0].to_ascii_lowercase();
                let path: Vec<String> = segs[1..].iter().map(|s| s.to_ascii_lowercase()).collect();
                let path_refs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
                if let Some(tn) = self.record_type_at_path(&base, &path_refs) {
                    if matches!(self.types.get(&tn), Some(TypeInfo::Record { .. })) {
                        self.alias_rec.insert(name.to_string(), tn);
                    }
                }
            }
        }
        self.aliases.insert(name.to_string(), e);
    }
}
