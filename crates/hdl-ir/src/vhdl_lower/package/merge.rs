//! Package-item merging: the transitive `use lib.pkg.all` / selected-item
//! merge into the current scope (`merge_package_rec`). Split out of
//! `package.rs` to keep every function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Recursive package merge (see `merge_package`). `visited` deduplicates
    /// the transitive closure across the recursion.
    pub(super) fn merge_package_rec(
        &mut self,
        p: &PackageIr,
        item: Option<&str>,
        force: bool,
        visited: &mut std::collections::HashSet<String>,
    ) {
        // Bulk-merge (`use lib.pkg.all`) of a package already merged into this
        // scope is idempotent — skip it (the transitive closure was merged
        // with it). Item-specific and forced merges always run.
        if item.is_none() && !force && visited.contains(&p.name.to_ascii_lowercase()) {
            return;
        }
        // `use pkg.enum_type;` makes the type's enumeration literals directly
        // visible along with the type mark (LRM 10.4 applied to a type mark;
        // matches Questa).
        let lit_ok = self.enum_lits_of(p, item);
        self.merge_types(p, item, force);
        self.merge_linked_types(p, item);
        self.merge_consts(p, item, lit_ok.as_ref(), force);
        self.merge_funcs_attrs(p, item);
        self.merge_rec_prot(p, item);
        self.merge_type_tables(p, item);
        // Use clauses are transitive through packages: `use work.p.all` also
        // exposes what `p` itself made visible via `use lib.q.all;`.
        if item.is_none() && visited.insert(p.name.to_ascii_lowercase()) {
            let uses = p.uses.clone();
            for u in uses {
                if let Some(q) = self.pkgs.get(&u).cloned() {
                    self.merge_package_rec(&q, None, false, visited);
                }
            }
        }
    }

    /// Enumeration literals of the selected type mark, when `item` names a
    /// type of this package — merged alongside the type mark.
    fn enum_lits_of(
        &self,
        p: &PackageIr,
        item: Option<&str>,
    ) -> Option<std::collections::HashSet<String>> {
        let i = item?;
        let (_, tinfo) = p.types.iter().find(|(tname, _)| tname == i)?;
        match tinfo {
            TypeInfo::Enum(lits) => Some(lits.iter().cloned().collect()),
            _ => None,
        }
    }

    /// Type marks: forced merges overwrite; plain merges fill gaps.
    fn merge_types(&mut self, p: &PackageIr, item: Option<&str>, force: bool) {
        for (tname, tinfo) in &p.types {
            if item.is_none_or(|i| i == tname) {
                if force {
                    self.types.insert(tname.clone(), tinfo.clone());
                } else {
                    self.types
                        .entry(tname.clone())
                        .or_insert_with(|| tinfo.clone());
                }
            }
        }
    }

    /// A selected type is visible with its structure (LRM 10.4): walking
    /// `r.f.g` needs the nested record's layout, and `a(i).f` the element
    /// record's, even though only the outer type mark was use'd. A selected
    /// constant exposes its own type mark's structure the same way —
    /// `use pkg.c_rec;` must make `c_rec.field` / `c_rec(i)` walkable even
    /// though only the constant was named. Merge the type infos reachable
    /// through field and element links from the same package alongside the
    /// selected name.
    fn merge_linked_types(&mut self, p: &PackageIr, item: Option<&str>) {
        let Some(i) = item else { return };
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut queue: Vec<String> = vec![i.to_ascii_lowercase()];
        if let Some((_, tn)) = p.const_tys.iter().find(|(n, _)| n.eq_ignore_ascii_case(i)) {
            let tn = tn.to_ascii_lowercase();
            if !seen.contains(&tn) {
                if let Some((_, ti)) = p.types.iter().find(|(n, _)| n.eq_ignore_ascii_case(&tn)) {
                    self.types.entry(tn.clone()).or_insert_with(|| ti.clone());
                    queue.push(tn);
                }
            }
        }
        while let Some(cur) = queue.pop() {
            if !seen.insert(cur.clone()) {
                continue;
            }
            let Some((_, t)) = p.types.iter().find(|(n, _)| n.eq_ignore_ascii_case(&cur)) else {
                continue;
            };
            let linked: Vec<String> = match t {
                TypeInfo::Record { .. } => p
                    .rec_field_tys
                    .iter()
                    .filter(|(r, _, _)| r.eq_ignore_ascii_case(&cur))
                    .map(|(_, _, ft)| ft.clone())
                    .collect(),
                TypeInfo::Array {
                    elem_name: Some(en),
                    ..
                } => vec![en.clone()],
                _ => Vec::new(),
            };
            for n in linked {
                let nl = n.to_ascii_lowercase();
                if !seen.contains(&nl) {
                    if let Some((_, ti)) =
                        p.types.iter().find(|(tn, _)| tn.eq_ignore_ascii_case(&nl))
                    {
                        self.types.entry(nl.clone()).or_insert_with(|| ti.clone());
                        queue.push(nl);
                    }
                }
            }
        }
    }

    /// Constants: the selected type's enumeration literals merge too, and
    /// forced merges overwrite.
    fn merge_consts(
        &mut self,
        p: &PackageIr,
        item: Option<&str>,
        lit_ok: Option<&std::collections::HashSet<String>>,
        force: bool,
    ) {
        for (cname, cval) in &p.consts {
            if item.is_none_or(|i| i == cname) || lit_ok.is_some_and(|l| l.contains(cname)) {
                if force {
                    Rc::make_mut(&mut self.consts).insert(cname.clone(), cval.clone());
                } else {
                    Rc::make_mut(&mut self.consts)
                        .entry(cname.clone())
                        .or_insert_with(|| cval.clone());
                }
            }
        }
    }

    /// Functions (the package body, with real bodies, follows the
    /// declaration — register_func replaces the earlier candidate) and
    /// attribute-declaration names.
    fn merge_funcs_attrs(&mut self, p: &PackageIr, item: Option<&str>) {
        for f in &p.functions {
            if item.is_none_or(|i| i == f.name.to_ascii_lowercase()) {
                self.register_func(f.clone());
            }
        }
        for a in &p.attr_decls {
            if item.is_none_or(|i| i == a) {
                self.attr_decls.insert(a.clone());
            }
        }
        for a in &p.alias_names {
            if item.is_none_or(|i| i == a) {
                self.pkg_aliases.insert(a.clone());
            }
        }
    }

    /// Record field types/dims, protected types (last wins: the package
    /// body's state fields + initializers follow the declaration), and the
    /// package-level signal name → type map.
    fn merge_rec_prot(&mut self, p: &PackageIr, item: Option<&str>) {
        for (r, f, t) in &p.rec_field_tys {
            self.rec_field_ty
                .entry((r.clone(), f.clone()))
                .or_insert_with(|| t.clone());
        }
        for (r, f, d) in &p.rec_field_dims {
            self.rec_field_dims
                .entry((r.clone(), f.clone()))
                .or_insert_with(|| d.clone());
        }
        for (n, pt) in &p.prot_tys {
            if item.is_none_or(|i| i == n) {
                self.prot_types.insert(n.clone(), pt.clone());
            }
        }
        for (n, tn) in &p.sig_types {
            self.pkg_sig_types
                .entry(n.clone())
                .or_insert_with(|| tn.clone());
        }
    }

    /// Item-gated fill-gap maps: package signal widths, constant types and
    /// dims, and the subtype width / element-width / range tables.
    fn merge_type_tables(&mut self, p: &PackageIr, item: Option<&str>) {
        for (n, w) in &p.sig_widths {
            self.pkg_sig_widths.entry(n.clone()).or_insert(*w);
        }
        for (n, tn) in &p.const_tys {
            if item.is_none_or(|i| i == n) {
                self.const_types
                    .entry(n.clone())
                    .or_insert_with(|| tn.clone());
            }
        }
        for (n, d) in &p.const_dims {
            if item.is_none_or(|i| i == n) {
                self.obj_dims.entry(n.clone()).or_insert_with(|| d.clone());
            }
        }
        for (n, w) in &p.type_widths {
            if item.is_none_or(|i| i == n) {
                self.type_widths.entry(n.clone()).or_insert(*w);
            }
        }
        for (n, w) in &p.type_elem {
            if item.is_none_or(|i| i == n) {
                self.type_elem.entry(n.clone()).or_insert(*w);
            }
        }
        for (n, d) in &p.type_dims {
            if item.is_none_or(|i| i == n) {
                self.type_dims.entry(n.clone()).or_insert_with(|| d.clone());
            }
        }
        for (n, a) in &p.type_asc {
            if item.is_none_or(|i| i == n) {
                self.type_asc.entry(n.clone()).or_insert(*a);
            }
        }
        for (n, f) in &p.subtype_resfn {
            if item.is_none_or(|i| i == n) {
                self.subtype_resfn
                    .entry(n.clone())
                    .or_insert_with(|| f.clone());
            }
        }
    }
}
