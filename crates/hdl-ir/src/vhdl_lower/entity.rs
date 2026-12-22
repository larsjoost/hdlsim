//! Entity lowering: the entity module, generic clauses/decls, and the port clause.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

use super::*;

/// Scope-table names snapshotted before the entity declarative part: entries
/// added while lowering it become the entity's exported maps (`entity_*`).
struct ScopeSet {
    consts: std::collections::HashSet<String>,
    types: std::collections::HashSet<String>,
    aliases: std::collections::HashSet<String>,
    alias_rec: std::collections::HashSet<String>,
    obj_dims: std::collections::HashSet<String>,
    obj_asc: std::collections::HashSet<String>,
}

/// The `map` entries whose keys are not in `before`.
fn new_entries<V: Clone>(
    map: &HashMap<String, V>,
    before: &std::collections::HashSet<String>,
) -> HashMap<String, V> {
    map.iter()
        .filter(|(k, _)| !before.contains(*k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

impl<'a> Lower<'a> {
    pub(super) fn lower_entity(&mut self, e: &SyntaxNode) -> ModuleIr {
        let kids = real_children(e);
        let name = kids
            .iter()
            .find(|k| {
                k.kind() == SyntaxKind::Ident
                    && !matches!(self.kw(k).as_str(), "entity" | "is" | "end" | "begin")
            })
            .map(|k| self.text(k))
            .unwrap_or_else(|| "<anon>".to_string());
        let mut module = ModuleIr {
            name,
            params: Vec::new(),
            ports: Vec::new(),
            signals: Vec::new(),
            assigns: Vec::new(),
            processes: Vec::new(),
            functions: Vec::new(),
            proc_dyn_locals: Vec::new(),
            instances: Vec::new(),
            time_unit_fs: 1_000_000,
            time_precision_fs: 1_000_000,
            is_vhdl: true,
            real_ranges: HashMap::new(),
            elem_dims: HashMap::new(),
            index_enums: HashMap::new(),
            sig_dims_debug: None,
        };
        self.names.clear();
        self.cur_entity = module.name.to_ascii_lowercase();
        self.cur_scope = module.name.clone();
        // Snapshot scope so the entity declarative part's constants/types can
        // be exported to the entity's architectures (SigMaps).
        let before = self.snapshot_scope();
        self.lower_entity_decls(&mut module, &kids);
        // Rebuild names from signals (ports registered above).
        self.names = module
            .signals
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.clone(), i as SigId))
            .collect();
        self.export_new_scope_entries(&before);
        // Snapshot the dims the lowerer believed for this unit BEFORE
        // snapshot_entity_maps clears the per-signal maps (the arch path
        // re-installs the entity's maps via install_entity_maps).
        module.sig_dims_debug = Some(self.sig_dims.clone());
        module.proc_dyn_locals = std::mem::take(&mut self.proc_dyn_locals);
        self.store_sig_dims(&mut module);
        self.snapshot_entity_maps(&module.name);
        if let Some(v) = &self.variant {
            if v.entity == module.name.to_ascii_lowercase() {
                module.name = format!("{}{}", module.name, v.suffix);
            }
        }
        module
    }
    /// The entity declarative part: every generic/port/object/type/alias/
    /// attribute/use item; per-item hidden signals go to `module.signals`.
    fn lower_entity_decls(&mut self, module: &mut ModuleIr, kids: &[SyntaxNode]) {
        for k in kids {
            // Arm the hidden-signal allocator for this phase (ports/generics
            // push directly into `module.signals`, so re-arm per item).
            self.extra_base = module.signals.len();
            self.extra_signals.clear();
            match k.kind() {
                SyntaxKind::GenericClause => self.lower_generic_clause(module, k),
                SyntaxKind::PortClause => self.lower_port_clause(module, k),
                SyntaxKind::ConstantDecl => self.lower_constant_decl(None, k),
                // Entity-level signals/variables are real module signals: an
                // architecture sees the entity's declarative region, so its
                // record member selects resolve in every architecture.
                SyntaxKind::SignalDecl => self.lower_signal_decl(module, k),
                SyntaxKind::VariableDecl => self.lower_signal_decl(module, k),
                SyntaxKind::TypeDecl => self.lower_type_decl(k),
                SyntaxKind::SubtypeDecl => self.lower_subtype_decl(k),
                SyntaxKind::ViewDecl => self.lower_view_decl(k),
                // Entity-declared subprograms: the architecture body sees the
                // entity's declarative region (LRM 10.1), so these must
                // register under the entity's scope key for the arch's
                // func_cands walk (same mechanism as arch-level functions).
                SyntaxKind::Function => self.lower_function_decl(module, k),
                SyntaxKind::AliasDecl => self.lower_alias_decl(k),
                SyntaxKind::AttrDecl => {
                    self.register_attr_decl(k);
                }
                SyntaxKind::UseClause => self.merge_use_clause(k),
                SyntaxKind::PackageInst => self.register_package_inst(k),
                SyntaxKind::FileDecl => self.lower_file_decl(k),
                _ => {}
            }
            for sig in self.extra_signals.drain(..) {
                module.signals.push(sig);
            }
            self.extra_base = module.signals.len();
        }
    }
    /// Names present in each scope table right now.
    fn snapshot_scope(&self) -> ScopeSet {
        ScopeSet {
            consts: self.consts.keys().cloned().collect(),
            types: self.types.keys().cloned().collect(),
            aliases: self.aliases.keys().cloned().collect(),
            alias_rec: self.alias_rec.keys().cloned().collect(),
            obj_dims: self.obj_dims.keys().cloned().collect(),
            obj_asc: self.obj_asc.keys().cloned().collect(),
        }
    }
    /// Names added to each scope table since `before` (see [`ScopeSet`]).
    fn export_new_scope_entries(&mut self, before: &ScopeSet) {
        self.entity_consts = new_entries(&self.consts, &before.consts);
        self.entity_types = new_entries(&self.types, &before.types);
        self.entity_aliases = new_entries(&self.aliases, &before.aliases);
        self.entity_alias_rec = new_entries(&self.alias_rec, &before.alias_rec);
        self.entity_obj_dims = new_entries(&self.obj_dims, &before.obj_dims);
        self.entity_obj_asc = new_entries(&self.obj_asc, &before.obj_asc);
    }
}
