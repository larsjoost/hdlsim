//! VHDL-2008 package instantiation lowering (`package p is new g generic
//! map (...)`): re-lowering the generic package in a fresh scope with the
//! `generic map` values as overrides. Split out of `package.rs` to keep
//! every function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Lower a VHDL-2008 package instantiation
    /// (`package p is new g generic map (X => v);`): re-lower the generic
    /// package `g` in a fresh scope with the `generic map` values overriding
    /// the generic defaults, and register the result under the new name `p`.
    pub(in crate::vhdl_lower) fn lower_package_inst(
        &mut self,
        node: &SyntaxNode,
    ) -> Option<PackageIr> {
        let kids = real_children(node);
        let inst_name = kids
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .find(|w| !matches!(w.as_str(), "package" | "is" | "new" | "generic" | "map"))
            .unwrap_or_default();
        let (unit, tp) = self.inst_target_package(&kids)?;
        let db = self.db;
        // Without the generic package's source we can't re-lower it; the
        // already-lowered items are still correct, so alias them under the
        // new name.
        let Some(src_root) = tp.src.clone() else {
            return Some(self.inst_alias(&tp, &inst_name));
        };
        // All declaration units of the generic package in its source file.
        let decl_nodes = self.inst_decl_nodes(&src_root, &unit);
        if decl_nodes.is_empty() {
            return Some(self.inst_alias(&tp, &inst_name));
        }
        // Fresh scope: builtins + this file's and the generic package's own
        // context clauses + all known packages.
        let mut lx2 = self.seed_inst_scope(&tp, &src_root);
        let (overrides, type_actuals) = inst_generic_overrides(&mut lx2, node, db);
        let mut pkg = PackageIr {
            name: inst_name,
            ..Default::default()
        };
        inst_merge_parts(&mut lx2, &mut pkg, &decl_nodes, &src_root, &overrides);
        bind_inst_type_actuals(&mut lx2, &mut pkg, &type_actuals);
        pkg.type_actuals = type_actuals;
        // The instance is fully bound (no longer generic); a further
        // instantiation of THIS package re-lowers the same generic source
        // with its own overrides (decl/src chain below).
        pkg.generics = Vec::new();
        pkg.decl = tp.decl.clone();
        pkg.src = tp.src.clone();
        Some(pkg)
    }

    /// The instantiated generic package: the last `.` component of the
    /// target Name, looked up in the known packages. E0401 when unknown.
    fn inst_target_package(&mut self, kids: &[SyntaxNode]) -> Option<(String, Rc<PackageIr>)> {
        let target = kids.iter().find(|k| k.kind() == SyntaxKind::Name)?;
        let target_text = self.text(target);
        let unit = target_text
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let Some(tp) = self.pkgs.get(&unit).cloned() else {
            let candidates: Vec<String> = self.pkgs.keys().cloned().collect();
            self.diags.push(Diagnostic {
                code: "E0401",
                severity: Severity::Error,
                span: Some(target.span()),
                message: format!("unknown package '{unit}' in package instantiation"),
                help: did_you_mean(&unit, candidates.iter())
                    .map(|s| format!("did you mean '{s}'?")),
            });
            return None;
        };
        Some((unit, tp))
    }

    /// Alias an already-lowered generic package under the instance's name.
    fn inst_alias(&self, tp: &PackageIr, inst_name: &str) -> PackageIr {
        let mut p = tp.clone();
        p.name = inst_name.to_string();
        p
    }

    /// All declaration units of the generic package in its source file
    /// (declaration carries the generic clause, body the subprograms).
    fn inst_decl_nodes(&self, src_root: &SyntaxNode, unit: &str) -> Vec<SyntaxNode> {
        real_children(src_root)
            .into_iter()
            .filter(|c| c.kind() == SyntaxKind::Package && package_decl_name(c, self.db) == unit)
            .collect()
    }

    /// Fresh scope for re-lowering the generic package's source: builtins +
    /// this file's and the generic package's own context clauses + all known
    /// packages. The enclosing scope (entity generics, constants, types) is
    /// visible in the `generic map` associations — but seeded WITHOUT the
    /// generic package's own exports: pass-0 merges each instantiation into
    /// the enclosing scope with force, so a second `package p2 is new g ...`
    /// in the same file would otherwise see g's items as pre-existing and
    /// export an empty delta.
    fn seed_inst_scope<'b>(&'b mut self, tp: &PackageIr, src_root: &SyntaxNode) -> Lower<'b> {
        let file_root = self.file_root.clone();
        let mut lx2 = Lower::new(self.db, self.diags);
        lx2.register_builtin_types();
        lx2.pkgs = self.pkgs.clone();
        lx2.funcs_ce = self.funcs_ce.clone();
        let tp_t: std::collections::HashSet<&String> = tp.types.iter().map(|(k, _)| k).collect();
        let tp_c: std::collections::HashSet<&String> = tp.consts.iter().map(|(k, _)| k).collect();
        lx2.consts = Rc::new(
            self.consts
                .iter()
                .filter(|(k, _)| !tp_c.contains(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
        lx2.types = self
            .types
            .iter()
            .filter(|(k, _)| !tp_t.contains(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if let Some(r) = &file_root {
            lx2.apply_context_clauses(r);
        }
        lx2.apply_context_clauses(src_root);
        lx2
    }
}

/// `generic map` associations: PortConn children with a leading Name.
/// Returns the constant overrides and the generic `type` parameter actuals
/// (`generic map (type T => u)`).
fn inst_generic_overrides(
    lx2: &mut Lower<'_>,
    node: &SyntaxNode,
    db: &SourceDb,
) -> (HashMap<String, Value>, Vec<(String, String)>) {
    let mut overrides: HashMap<String, Value> = HashMap::new();
    let mut type_actuals: Vec<(String, String)> = Vec::new();
    for k in real_children(node) {
        if k.kind() != SyntaxKind::PortConn {
            continue;
        }
        let ck = real_children(&k);
        let Some((n, e)) = inst_assoc_formal(db, &ck) else {
            continue;
        };
        let ex = lx2.lower_expr(e, &lx2.consts.clone());
        match lx2.ce_env(&ex, &HashMap::new()) {
            Some(v) => {
                overrides.insert(n, v);
            }
            // Not a constant: a generic `type` parameter bound to an
            // actual type name (`generic map (type T => u)`).
            None if matches!(e.kind(), SyntaxKind::Name) => {
                let actual = db
                    .span_text(e.span())
                    .trim()
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !actual.is_empty() {
                    type_actuals.push((n, actual));
                }
            }
            None => lx2.warn(
                e.span(),
                format!(
                    "generic '{n}' has a non-constant value in the package instantiation; keeping its default"
                ),
            ),
        }
    }
    (overrides, type_actuals)
}

/// One `generic map` association child: `(formal, actual-expression)`. The
/// `=>` arrow is the first adjacent `=` `>` punct pair (the `assoc_formal`
/// logic inlined — `self` is borrowed by `lx2`); in a positional association
/// the leading Name is the actual itself, not a formal — treating it as a
/// formal would drop the connection. `None` when the child carries no
/// expression.
fn inst_assoc_formal<'n>(db: &SourceDb, ck: &'n [SyntaxNode]) -> Option<(String, &'n SyntaxNode)> {
    let name_pos = ck
        .windows(2)
        .position(|w| {
            w[0].kind() == SyntaxKind::Punct
                && db.span_text(w[0].span()).trim() == "="
                && w[1].kind() == SyntaxKind::Punct
                && db.span_text(w[1].span()).trim() == ">"
        })
        .and_then(|arrow| {
            ck[..arrow]
                .iter()
                .rposition(|c| c.kind() == SyntaxKind::Name)
        });
    let assoc = name_pos.map(|i| db.span_text(ck[i].span()).trim().to_ascii_lowercase());
    let expr = ck
        .iter()
        .enumerate()
        .rev()
        .find(|(i, c)| Some(*i) != name_pos && is_expr_node(c.kind()))
        .map(|(_, c)| c);
    Some((assoc?, expr?))
}

/// Lower each declaration unit of the generic package (spec carries the
/// generic clause, body the subprograms) and extend the instance's item
/// lists.
fn inst_merge_parts(
    lx2: &mut Lower<'_>,
    pkg: &mut PackageIr,
    decl_nodes: &[SyntaxNode],
    src_root: &SyntaxNode,
    overrides: &HashMap<String, Value>,
) {
    for dn in decl_nodes {
        let part = lx2.lower_package(dn, src_root, overrides);
        pkg.types.extend(part.types);
        pkg.consts.extend(part.consts);
        pkg.functions.extend(part.functions);
        pkg.uses.extend(part.uses);
        pkg.attr_decls.extend(part.attr_decls);
        pkg.alias_names.extend(part.alias_names);
        pkg.rec_field_tys.extend(part.rec_field_tys);
        pkg.rec_field_dims.extend(part.rec_field_dims);
        pkg.prot_tys.extend(part.prot_tys);
        pkg.sig_types.extend(part.sig_types);
        pkg.type_widths.extend(part.type_widths);
        pkg.type_dims.extend(part.type_dims);
        pkg.type_elem.extend(part.type_elem);
        pkg.type_asc.extend(part.type_asc);
        pkg.sig_widths.extend(part.sig_widths);
        pkg.const_tys.extend(part.const_tys);
        pkg.const_dims.extend(part.const_dims);
        if pkg.generics.is_empty() {
            pkg.generics = part.generics;
        }
    }
}

/// Bind generic type parameters to their actual types in the instance's
/// exported types, so `use work.p.all` exposes the real type (and package
/// bodies of the instance see it).
fn bind_inst_type_actuals(
    lx2: &mut Lower<'_>,
    pkg: &mut PackageIr,
    type_actuals: &[(String, String)],
) {
    for (formal, actual) in type_actuals {
        if let Some(ti) = lx2.types.get(actual).cloned() {
            match pkg.types.iter_mut().find(|(k, _)| k == formal) {
                Some(e) => e.1 = ti,
                None => pkg.types.push((formal.clone(), ti)),
            }
        }
    }
}
