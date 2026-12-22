//! Package body/spec lowering: the declarative-item walk that lowers a
//! package's contents in the current scope, and the exported-item delta
//! collected for cross-file `use` clauses. Split out of `package.rs` to keep
//! every function at its standards baseline.

use super::*;

/// The declarative-item outputs of a package body/spec walk: functions
/// (with their registration order), package-level signal type/width
/// records, transitive `use` units, and attribute-declaration names.
struct PkgItems {
    functions: Vec<FuncIr>,
    sig_types: Vec<(String, String)>,
    sig_widths: Vec<(String, usize)>,
    uses: Vec<String>,
    attr_decls: Vec<String>,
}

/// Record field dims `(record, field, [(low, size)])` — the exported
/// `rec_field_dims` delta.
type RecFieldDimVec = Vec<(String, String, Vec<(i64, usize)>)>;

/// Per-name dimension list `[(low, size), …]` — the exported `type_dims` /
/// `const_dims` delta.
type DimList = Vec<(String, Vec<(i64, usize)>)>;

/// Record-side package exports: record field types/dims (nested record
/// selects and field-slice remaps in `use`ing files) and protected-type
/// layouts (the body's entry with state fields + initializers wins).
struct RecProtExports {
    rec_field_tys: Vec<(String, String, String)>,
    rec_field_dims: RecFieldDimVec,
    prot_tys: Vec<(String, ProtType)>,
}

/// Vector-subtype tables of the package's vector types, consulted by
/// `resolve_type` in `use`ing files (per-file maps don't cross files).
struct SubtypeExports {
    type_widths: Vec<(String, usize)>,
    type_elem: Vec<(String, usize)>,
    type_dims: DimList,
    type_asc: Vec<(String, bool)>,
    subtype_resfn: Vec<(String, String)>,
}

/// Typed-constant tables of the package's constants (record-typed constant
/// selects and multidimensional-constant attribute folds in `use`ing files).
struct ConstExports {
    const_tys: Vec<(String, String)>,
    const_dims: DimList,
}

impl PkgItems {
    /// Fresh item bundle; `uses` starts from the file's context clauses,
    /// minus the package's own name (a package does not use itself).
    fn new(db: &SourceDb, root: &SyntaxNode, name: &str) -> Self {
        let mut uses: Vec<String> = context_units(db, root);
        uses.retain(|u| u != name);
        Self {
            functions: Vec::new(),
            sig_types: Vec::new(),
            sig_widths: Vec::new(),
            uses,
            attr_decls: Vec::new(),
        }
    }
}

impl<'a> Lower<'a> {
    /// Lower a package body/spec in the current scope and collect the items
    /// it added as a [`PackageIr`] for cross-file `use` clauses.
    pub(in crate::vhdl_lower) fn lower_package(
        &mut self,
        p: &SyntaxNode,
        root: &SyntaxNode,
        overrides: &HashMap<String, Value>,
    ) -> PackageIr {
        // `package NAME is …` / `package body NAME is …` both yield NAME.
        let name = package_decl_name(p, self.db);
        self.cur_scope = name.to_ascii_lowercase();
        let kids0 = real_children(p);
        self.seed_package_body(&kids0, &name);
        let types_before: std::collections::HashMap<String, TypeInfo> = self.types.clone();
        let consts_before = self.consts.clone();
        // Snapshot so the body's protected-type entry is exported too.
        let prot_before = self.prot_types.clone();
        // Snapshot so the package's own alias declarations export as a
        // delta (same pattern as types/consts above).
        let aliases_before: std::collections::HashSet<String> =
            self.aliases.keys().cloned().collect();
        let generics = self.package_generics(p, overrides);
        let mut items = PkgItems::new(self.db, root, &name.to_ascii_lowercase());
        self.lower_package_items(p, &mut items);
        let mut functions = items.functions;
        functions.append(&mut self.pending_funcs); // prot-type methods + ctors
        let types = self.exported_types(&types_before);
        let consts = self.exported_consts(&consts_before);
        let (rec_prot, subtypes, consts_exp) =
            self.pkg_export_tables(&types, &prot_before, &consts);
        PackageIr {
            name,
            types,
            consts,
            functions,
            generics,
            type_actuals: Vec::new(),
            rec_field_tys: rec_prot.rec_field_tys,
            rec_field_dims: rec_prot.rec_field_dims,
            prot_tys: rec_prot.prot_tys,
            sig_types: items.sig_types,
            sig_widths: items.sig_widths,
            const_tys: consts_exp.const_tys,
            type_widths: subtypes.type_widths,
            type_dims: subtypes.type_dims,
            type_elem: subtypes.type_elem,
            type_asc: subtypes.type_asc,
            subtype_resfn: subtypes.subtype_resfn,
            const_dims: consts_exp.const_dims,
            decl: Some(p.clone()),
            src: Some(root.clone()),
            uses: items.uses,
            attr_decls: items.attr_decls,
            alias_names: self
                .aliases
                .keys()
                .filter(|k| !aliases_before.contains(*k))
                .cloned()
                .collect(),
        }
    }

    /// The three export tables of a package (record/protected, subtype,
    /// constants), split out of `lower_package` for the line budget.
    fn pkg_export_tables(
        &self,
        types: &[(String, TypeInfo)],
        prot_before: &HashMap<String, ProtType>,
        consts: &[(String, Value)],
    ) -> (RecProtExports, SubtypeExports, ConstExports) {
        (
            self.pkg_rec_prot_exports(types, prot_before),
            self.pkg_subtype_tables(types),
            self.pkg_const_exports(consts),
        )
    }

    /// A package body sees the package declaration's items, even when the
    /// declaration lives in another file compiled earlier: merge the
    /// already-registered declaration into scope first.
    fn seed_package_body(&mut self, kids0: &[SyntaxNode], name: &str) {
        if kids0
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "body")
        {
            if let Some(decl) = self.pkgs.get(&name.to_ascii_lowercase()).cloned() {
                self.merge_package(&decl, None, false);
                // A package body also sees its declaration's context clauses
                // (bodies often repeat no `use` clauses of their own).
                if let Some(src) = &decl.src {
                    let src = src.clone();
                    self.apply_context_clauses(&src);
                }
            }
        }
    }

    /// VHDL-2008 generic clause first, so constants/types declared after it
    /// see the generic values (`generic map` overrides win over defaults).
    fn package_generics(
        &mut self,
        p: &SyntaxNode,
        overrides: &HashMap<String, Value>,
    ) -> Vec<(String, Value)> {
        let mut generics: Vec<(String, Value)> = Vec::new();
        for d in real_children(p) {
            if d.kind() == SyntaxKind::GenericClause {
                for (n, v, _ty) in self.lower_generic_decls(&d, overrides) {
                    generics.push((n.to_ascii_lowercase(), v));
                }
            }
        }
        generics
    }

    /// Package declarations: constants, types, and function bodies become
    /// visible in this file.
    fn lower_package_items(&mut self, p: &SyntaxNode, items: &mut PkgItems) {
        for d in real_children(p) {
            match d.kind() {
                SyntaxKind::ConstantDecl => self.lower_constant_decl(None, &d),
                SyntaxKind::TypeDecl => self.lower_type_decl(&d),
                SyntaxKind::SubtypeDecl => self.lower_subtype_decl(&d),
                SyntaxKind::ViewDecl => self.lower_view_decl(&d),
                SyntaxKind::AliasDecl => self.export_alias_signal(&d, &mut items.sig_types),
                SyntaxKind::AttrDecl => {
                    if let Some(a) = self.register_attr_decl(&d) {
                        items.attr_decls.push(a);
                    }
                }
                SyntaxKind::UseClause => {
                    items.uses.extend(use_clause_units(&d, self.db));
                    self.merge_use_clause(&d);
                }
                SyntaxKind::PackageInst => self.register_package_inst(&d),
                SyntaxKind::FileDecl => self.lower_file_decl(&d),
                SyntaxKind::SignalDecl | SyntaxKind::VariableDecl => {
                    self.export_pkg_signal(&d, &mut items.sig_types, &mut items.sig_widths)
                }
                SyntaxKind::Function => {
                    // Functions with parameter-dependent local widths (e.g.
                    // `variable v : unsigned(a'length-1 downto 0);` in
                    // std_logic_arith) lower fine in slot space — the width just
                    // defaults when the constraint cannot be const-evaled. Only
                    // constant *initializers* calling such functions fall back to
                    // X (reported separately at the initializer).
                    if let Some(f) = self.lower_function_node(&d) {
                        self.register_func(f.clone());
                        items.functions.push(f);
                    }
                }
                _ => {}
            }
        }
    }

    /// `alias runner_phase is runner(...)` where runner is a package-level
    /// signal: export the alias name like the signal, so using files resolve
    /// bare `runner_phase`.
    fn export_alias_signal(&mut self, d: &SyntaxNode, sig_types: &mut Vec<(String, String)>) {
        self.lower_alias_decl(d);
        let ak = real_children(d);
        if let Some(npos) = ak.iter().position(|k| k.kind() == SyntaxKind::Name) {
            let aname = self.kw(&ak[npos]);
            if let Some(is_pos) = ak
                .iter()
                .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "is")
            {
                if let Some(target) = ak[is_pos + 1..].iter().find(|k| is_expr_node(k.kind())) {
                    let ttext = self.text(target);
                    let base = ttext
                        .split(['.', '('])
                        .next()
                        .unwrap_or(ttext.as_str())
                        .to_ascii_lowercase();
                    if let Some(tn) = self.pkg_sig_types.get(&base).cloned() {
                        self.pkg_sig_types.insert(aname.clone(), tn.clone());
                        sig_types.push((aname, tn));
                    }
                }
            }
        }
    }

    /// Package-level signal / shared variable: remember name →
    /// type so `name.field` / `name.method(...)` resolve in the
    /// package body (not simulated).
    fn export_pkg_signal(
        &mut self,
        d: &SyntaxNode,
        sig_types: &mut Vec<(String, String)>,
        sig_widths: &mut Vec<(String, usize)>,
    ) {
        let dk = real_children(d);
        let colon = dk
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":");
        if let Some(c) = colon {
            let names: Vec<String> = dk[..c]
                .iter()
                .filter(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.kw(k))
                .collect();
            let tmark = dk[c + 1..].iter().find(|k| k.kind() == SyntaxKind::Name);
            if let Some(tm) = tmark {
                let tn = self
                    .kw(tm)
                    .rsplit('.')
                    .next()
                    .unwrap_or_default()
                    .to_string();
                let constraint = dk[c + 1..].iter().find(|k| k.kind() == SyntaxKind::Range);
                // Width is best-effort here (package-level signals are
                // not simulated): never emit "unknown type" from this
                // bookkeeping — the declaration itself was checked
                // when the package body was lowered.
                self.suppress_err += 1;
                let (w, _, _, _) = self.resolve_type(tm, constraint, d.span());
                self.suppress_err -= 1;
                for n in names {
                    self.pkg_sig_types.insert(n.clone(), tn.clone());
                    sig_types.push((n.clone(), tn.clone()));
                    sig_widths.push((n, w));
                }
            }
        }
    }

    /// Types this package added (`use`ing files see new type marks; forced
    /// merges from instantiations can override — the delta is what matters).
    /// A package's own declarations must be exported even when a `use`d
    /// package already brought a same-named type into scope (e.g. a package
    /// imports another's `complex_array_t`, then declares its own array of a
    /// different element) — keep new or overridden entries, mirroring
    /// `exported_consts`. Equal entries stay skipped: the imported homograph
    /// is structurally identical, so downstream resolution is unaffected.
    fn exported_types(
        &self,
        types_before: &std::collections::HashMap<String, TypeInfo>,
    ) -> Vec<(String, TypeInfo)> {
        self.types
            .iter()
            .filter(|(k, v)| types_before.get(*k) != Some(*v))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Constants this package added. A package's own declarations must be
    /// exported even when a `use`d package already brought a same-named
    /// const into scope (e.g. an enum label like ENABLED vs
    /// OsvvmOptionsType's) — keep new or overridden entries.
    /// Single-character consts are usually char-type enum literals ('U',
    /// '0', ...); they stay harmless in the package because name resolution
    /// checks signals before constants.
    fn exported_consts(&self, consts_before: &Rc<HashMap<String, Value>>) -> Vec<(String, Value)> {
        self.consts
            .iter()
            .filter(|(k, v)| consts_before.get(*k) != Some(*v))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Record field types/dims of the package's types (walking `r.f.g` in a
    /// `use`ing file needs the nested record's layout), and protected-type
    /// layouts — the body's entry (state fields + initializers) wins over
    /// the declaration's.
    fn pkg_rec_prot_exports(
        &self,
        types: &[(String, TypeInfo)],
        prot_before: &HashMap<String, ProtType>,
    ) -> RecProtExports {
        let type_names: std::collections::HashSet<&String> = types.iter().map(|(k, _)| k).collect();
        let rec_field_tys = self
            .rec_field_ty
            .iter()
            .filter(|((r, _), _)| type_names.contains(r))
            .map(|((r, f), t)| (r.clone(), f.clone(), t.clone()))
            .collect();
        let rec_field_dims = self
            .rec_field_dims
            .iter()
            .filter(|((r, _), _)| type_names.contains(r))
            .map(|((r, f), d)| (r.clone(), f.clone(), d.clone()))
            .collect();
        let prot_tys = self
            .prot_types
            .iter()
            .filter(|(n, pt)| {
                type_names.contains(n)
                    || prot_before.get(*n).is_none_or(|old| {
                        old.fields != pt.fields
                            || old.methods != pt.methods
                            || old.inits.len() != pt.inits.len()
                    })
            })
            .map(|(n, pt)| (n.clone(), pt.clone()))
            .collect();
        RecProtExports {
            rec_field_tys,
            rec_field_dims,
            prot_tys,
        }
    }

    /// Subtype width / range / element-width tables of the package's vector
    /// types: a vector subtype declared here must keep its width when
    /// another file `use`s this package (`resolve_type` consults the width
    /// map for Vector types; per-file maps don't cross files) — same shape
    /// rules for the range (`sig'range` needs the low bound) and the element
    /// width (`string` subtypes are character arrays; value-shape folds must
    /// divide by 8, not 1, in files that `use` this package).
    fn pkg_subtype_tables(&self, types: &[(String, TypeInfo)]) -> SubtypeExports {
        // Subtype widths: only entries recorded in this file's map survive.
        let type_widths = types
            .iter()
            .filter(|(n, t)| {
                matches!(t, TypeInfo::Vector { .. }) && self.type_widths.contains_key(n.as_str())
            })
            .filter_map(|(n, _)| self.type_widths.get(n.as_str()).map(|w| (n.clone(), *w)))
            .collect();
        let type_elem = types
            .iter()
            .filter(|(_, t)| matches!(t, TypeInfo::Vector { .. }))
            .filter_map(|(n, _)| self.type_elem.get(n.as_str()).map(|e| (n.clone(), *e)))
            .collect();
        let type_dims = types
            .iter()
            .filter(|(_, t)| matches!(t, TypeInfo::Vector { .. }))
            .filter_map(|(n, _)| {
                self.type_dims
                    .get(n.as_str())
                    .cloned()
                    .map(|d| (n.clone(), d))
            })
            .collect();
        let type_asc = types
            .iter()
            .filter(|(_, t)| matches!(t, TypeInfo::Vector { .. }))
            .filter_map(|(n, _)| self.type_asc.get(n.as_str()).map(|a| (n.clone(), *a)))
            .collect();
        let subtype_resfn = self
            .subtype_resfn
            .iter()
            .map(|(n, f)| (n.clone(), f.clone()))
            .collect();
        SubtypeExports {
            type_widths,
            type_elem,
            type_dims,
            type_asc,
            subtype_resfn,
        }
    }

    /// Typed-constant tables of the package's constants: `(name, type mark)`
    /// so `pkg_const.field` (record-typed constant select) resolves, and
    /// array dims from the constant's decl constraint so
    /// `'length(d)`/`'high(d)` on an imported multidimensional constant
    /// folds in files that `use` the package.
    fn pkg_const_exports(&self, consts: &[(String, Value)]) -> ConstExports {
        let const_names: std::collections::HashSet<&String> =
            consts.iter().map(|(k, _)| k).collect();
        let const_tys = self
            .const_types
            .iter()
            .filter(|(k, _)| const_names.contains(k))
            .map(|(k, t)| (k.clone(), t.clone()))
            .collect();
        let const_dims = self
            .obj_dims
            .iter()
            .filter(|(k, _)| const_names.contains(k))
            .map(|(k, d)| (k.clone(), d.clone()))
            .collect();
        ConstExports {
            const_tys,
            const_dims,
        }
    }
}
