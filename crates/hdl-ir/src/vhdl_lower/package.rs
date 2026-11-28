//! Package lowering and scope merging: FuncIr registration, package merge (transitive use-clause expansion), and package instantiations. Package body/spec lowering lives in the `lower` child, item merging in `merge`.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

mod lower;
mod merge;

use super::*;

impl<'a> Lower<'a> {
    /// Merge a package's items into scope: all of them, or only `item`.
    /// Built-in type marks win (`or_insert`), so e.g. `std_logic` keeps the
    /// 1-bit scalar model even though ieee.std_logic_1164 declares it as a
    /// resolved 9-state subtype.
    /// With `force`, an instantiated package's items override existing ones
    /// (e.g. the generic package's own defaults that leaked into scope while
    /// it was lowered); otherwise built-ins and earlier bindings win.
    /// Register a lowered function/procedure. Overloads (same name, other
    /// signatures) coexist as separate candidates. A candidate with the same
    /// signature (formal count and widths) replaces the earlier one: package
    /// bodies follow specs and real bodies follow pre-registered stubs, and
    /// the body is the one that must execute.
    pub(super) fn register_func(&mut self, f: FuncIr) {
        let cands = self.funcs.entry(f.name.to_ascii_lowercase()).or_default();
        let sig = |c: &FuncIr| {
            c.args.len() == f.args.len()
                && c.args.iter().map(|a| a.1).eq(f.args.iter().map(|a| a.1))
        };
        let is_stub = |c: &FuncIr| crate::ir::is_bodiless(&c.body);
        // A spec stub followed by its body: the body replaces the stub and
        // inherits the spec's interface defaults (`w : natural := 8`); a
        // stub never displaces a real body. Two REAL bodies with the same
        // formal widths are genuine overloads the width model cannot
        // separate (`round(signed)` vs `round(std_ulogic_vector)`, both
        // w1) — they must coexist, or a type-conversion call inside one of
        // them (`round(signed(arg))` in the suv body) resolves back to the
        // executing function itself and recurses forever.
        // Stub matching is by name + arity, not formal widths: the stub's
        // widths are placeholders (`subprogram_stub` registers every formal
        // at 32), so a width-equality match never fires for a body whose
        // formal resolves differently (`string` → 8) — the placeholder stub
        // stayed registered beside its own body and dispatch matched an
        // actual to the placeholder width, const-evaluating the call to X
        // (every `f("abc", n)`-shaped constant initializer).
        if is_stub(&f)
            && cands
                .iter()
                .any(|c| c.args.len() == f.args.len() && !is_stub(c))
        {
            return;
        }
        if crate::debug::TRACE_OVERLOAD.load(std::sync::atomic::Ordering::Relaxed)
            && !is_stub(&f)
            && cands.iter().any(|c| sig(c) && !is_stub(c))
        {
            let span_of = |c: &FuncIr| match &c.body {
                Stmt::Spanned { span, .. } => Some((span.file.0, span.start)),
                _ => None,
            };
            eprintln!(
                "overload {:?} arity={} widths {:?} spans {:?}",
                f.name,
                f.args.len(),
                f.args.iter().map(|a| a.1).collect::<Vec<_>>(),
                cands
                    .iter()
                    .filter(|c| sig(c) && !is_stub(c))
                    .filter_map(span_of)
                    .chain(span_of(&f))
                    .collect::<Vec<_>>(),
            );
        }
        // Same placeholder-width rule for the replacement: find the stub by
        // name + arity so the body takes over the spec's slot even when the
        // resolved formal widths differ from the stub's placeholders.
        match cands
            .iter()
            .position(|c| c.args.len() == f.args.len() && is_stub(c))
        {
            Some(i) => {
                // The spec's interface carries the formals' defaults, the
                // body's capture usually records none — keep them when the
                // replacement records none.
                let mut f = f;
                if !f.defaults.iter().any(|d| d.is_some())
                    && cands[i].defaults.iter().any(|d| d.is_some())
                {
                    f.defaults = cands[i].defaults.clone();
                }
                cands[i] = f;
            }
            None => cands.push(f),
        }
    }

    pub(super) fn merge_package(&mut self, p: &PackageIr, item: Option<&str>, force: bool) {
        let mut visited = std::mem::take(&mut self.merged_all);
        self.merge_package_rec(p, item, force, &mut visited);
        self.merged_all = visited;
    }

    /// Register a `package p is new g generic map (...);` found in a
    /// declarative part: instantiate it, make its items visible in the
    /// current scope (overriding the generic package's defaults), and add it
    /// to the known-package map so a following `use work.p.all;` resolves.
    pub(super) fn register_package_inst(&mut self, d: &SyntaxNode) {
        if let Some(q) = self.lower_package_inst(d) {
            let key = q.name.to_ascii_lowercase();
            self.merge_package(&q, None, true);
            self.pkgs.insert(key.clone(), Rc::new(q.clone()));
            self.inst_packages.push(q);
        }
    }

    /// Lower a VHDL-2008 package instantiation
    /// (`package p is new g generic map (X => v);`): re-lower the generic
    /// package `g` in a fresh scope with the `generic map` values overriding
    /// the generic defaults, and register the result under the new name `p`.
    pub(super) fn lower_package_inst(&mut self, node: &SyntaxNode) -> Option<PackageIr> {
        let kids = real_children(node);
        let inst_name = kids
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .find(|w| !matches!(w.as_str(), "package" | "is" | "new" | "generic" | "map"))
            .unwrap_or_default();
        let target = kids.iter().find(|k| k.kind() == SyntaxKind::Name)?;
        let target_text = self.text(target);
        let db = self.db;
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
        // Without the generic package's source we can't re-lower it; the
        // already-lowered items are still correct, so alias them under the
        // new name.
        let Some(src_root) = tp.src.clone() else {
            let mut p = (*tp).clone();
            p.name = inst_name;
            return Some(p);
        };
        // All declaration units of the generic package in its source file
        // (declaration carries the generic clause, body the subprograms).
        let decl_nodes: Vec<SyntaxNode> = real_children(&src_root)
            .into_iter()
            .filter(|c| c.kind() == SyntaxKind::Package && package_decl_name(c, db) == unit)
            .collect();
        if decl_nodes.is_empty() {
            let mut p = (*tp).clone();
            p.name = inst_name;
            return Some(p);
        }
        // Fresh scope: builtins + this file's and the generic package's own
        // context clauses + all known packages.
        let file_root = self.file_root.clone();
        let mut lx2 = Lower::new(self.db, self.diags);
        lx2.register_builtin_types();
        lx2.pkgs = self.pkgs.clone();
        lx2.funcs_ce = self.funcs_ce.clone();
        // The enclosing scope (entity generics, constants, types) is visible in
        // the `generic map` associations — but seed it WITHOUT the generic
        // package's own exports: pass-0 merges each instantiation into the
        // enclosing scope with force, so a second `package p2 is new g ...` in
        // the same file would otherwise see g's items as pre-existing and
        // export an empty delta.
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
        lx2.apply_context_clauses(&src_root);
        // `generic map` associations: PortConn children with a leading Name.
        let mut overrides: HashMap<String, Value> = HashMap::new();
        let mut type_actuals: Vec<(String, String)> = Vec::new();
        for k in real_children(node) {
            if k.kind() != SyntaxKind::PortConn {
                continue;
            }
            let ck = real_children(&k);
            // `assoc_formal` logic inlined (self is borrowed by `lx2`); the
            // arrow is the first adjacent `=` `>` punct pair.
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
            if let (Some(n), Some(e)) = (assoc, expr) {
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
        }
        let mut pkg = PackageIr {
            name: inst_name,
            ..Default::default()
        };
        for dn in &decl_nodes {
            let part = lx2.lower_package(dn, &src_root, &overrides);
            pkg.types.extend(part.types);
            pkg.consts.extend(part.consts);
            pkg.functions.extend(part.functions);
            pkg.uses.extend(part.uses);
            pkg.attr_decls.extend(part.attr_decls);
            pkg.rec_field_tys.extend(part.rec_field_tys);
            pkg.rec_field_dims.extend(part.rec_field_dims);
            pkg.prot_tys.extend(part.prot_tys);
            pkg.sig_types.extend(part.sig_types);
            pkg.type_widths.extend(part.type_widths);
            pkg.type_dims.extend(part.type_dims);
            pkg.type_elem.extend(part.type_elem);
            pkg.sig_widths.extend(part.sig_widths);
            pkg.const_tys.extend(part.const_tys);
            pkg.const_dims.extend(part.const_dims);
            if pkg.generics.is_empty() {
                pkg.generics = part.generics;
            }
        }
        // Bind generic type parameters to their actual types in the instance's
        // exported types, so `use work.p.all` exposes the real type (and package
        // bodies of the instance see it).
        for (formal, actual) in &type_actuals {
            if let Some(ti) = lx2.types.get(actual).cloned() {
                match pkg.types.iter_mut().find(|(k, _)| k == formal) {
                    Some(e) => e.1 = ti,
                    None => pkg.types.push((formal.clone(), ti)),
                }
            }
        }
        pkg.type_actuals = type_actuals;
        // The instance is fully bound (no longer generic); a further
        // instantiation of THIS package re-lowers the same generic source
        // with its own overrides (decl/src chain below).
        pkg.generics = Vec::new();
        pkg.decl = tp.decl.clone();
        pkg.src = tp.src.clone();
        Some(pkg)
    }
}
