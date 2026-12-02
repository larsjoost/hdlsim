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

/// Vector/memory type marks whose unconstrained objects elaboration sizes.
const UNCON_VECTOR_TYPES: [&str; 5] = [
    "std_ulogic_vector",
    "std_logic_vector",
    "unsigned",
    "signed",
    "bit_vector",
];

/// Optional array dims `(low, width)` of an object, as stored in `obj_dims`.
type OptDims = Option<Vec<(i64, usize)>>;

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
            instances: Vec::new(),
            time_unit_fs: 1_000_000,
            is_vhdl: true,
            real_ranges: HashMap::new(),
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

    pub(super) fn lower_generic_clause(&mut self, module: &mut ModuleIr, g: &SyntaxNode) {
        let overrides = self
            .variant
            .as_ref()
            .filter(|v| v.entity == self.cur_entity)
            .map(|v| v.overrides.clone())
            .unwrap_or_default();
        for (name, def, ty) in self.lower_generic_decls(g, &overrides) {
            module.params.push(ParamIr {
                name,
                default: def,
                ty,
            });
        }
    }

    /// Lower the `GenericDecl`s of a generic clause into `consts` and return
    /// `(name, value)` per generic; `overrides` replaces declared defaults.
    pub(super) fn lower_generic_decls(
        &mut self,
        g: &SyntaxNode,
        overrides: &HashMap<String, Value>,
    ) -> Vec<(String, Value, Option<String>)> {
        let mut out = Vec::new();
        for d in real_children(g)
            .into_iter()
            .filter(|k| k.kind() == SyntaxKind::GenericDecl)
        {
            let (names, dk, colon) = self.generic_decl_parts(&d);
            let after = &dk[colon.map_or(0, |c| c + 1)..];
            let type_mark = self.iface_type_mark(after);
            let constraint = after.iter().find(|k| k.kind() == SyntaxKind::Range);
            let eq = after
                .iter()
                .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=");
            let default = eq
                .and_then(|e| {
                    after[e + 1..]
                        .iter()
                        .find(|k| is_expr_node(k.kind()))
                        .cloned()
                })
                .or_else(|| {
                    after
                        .iter()
                        .find(|k| is_expr_node(k.kind()) && k.kind() != SyntaxKind::Name)
                        .cloned()
                });
            if self.is_generic_box(&dk, after) {
                for n in &names {
                    self.types.insert(n.to_ascii_lowercase(), TypeInfo::Scalar);
                }
                continue;
            }
            let span = d.span();
            let (width, signed, _, _) = match type_mark {
                Some(tm) => self.resolve_type(tm, constraint, span),
                None => (32, false, None, false),
            };
            let def = self.generic_default_value(default.as_ref(), type_mark, width);
            let _ = (width, signed);
            let gen_ty = self.generic_type_mark_name(type_mark);
            let (gen_dims, gen_dirs) =
                self.generic_dims(type_mark, constraint, default.as_ref(), &def);
            out.extend(self.register_generic_names(
                &names, &d, type_mark, &def, &gen_ty, &gen_dims, &gen_dirs, overrides,
            ));
        }
        out
    }

    /// The declared names and children of one generic declaration; `colon`
    /// splits the children (`None` = everything is the type part).
    fn generic_decl_parts(&self, d: &SyntaxNode) -> (Vec<String>, Vec<SyntaxNode>, Option<usize>) {
        let dk = real_children(d);
        let colon = dk
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":");
        let names = match colon {
            Some(c) => dk[..c]
                .iter()
                .filter(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k))
                .collect(),
            None => dk
                .iter()
                .filter(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k))
                .collect(),
        };
        (names, dk, colon)
    }

    /// A generic *type* parameter (box): `type T;` or the `T : type` form.
    fn is_generic_box(&self, dk: &[SyntaxNode], after: &[SyntaxNode]) -> bool {
        dk.iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "type")
            || after
                .iter()
                .find(|k| k.kind() == SyntaxKind::Name)
                .is_some_and(|k| self.kw(k) == "type")
    }

    /// The generic's default: the `:= expr` const-folded with `str_ctx`
    /// armed, else `X(width)`.
    fn generic_default_value(
        &mut self,
        default: Option<&SyntaxNode>,
        type_mark: Option<&SyntaxNode>,
        width: usize,
    ) -> Value {
        default
            .and_then(|e| {
                let saved = self.str_ctx;
                self.str_ctx = type_mark.as_ref().is_some_and(|tm| self.string_typed(tm));
                let ex = self.lower_expr(e, &HashMap::new());
                self.str_ctx = saved;
                self.ce_env(&ex, &HashMap::new())
            })
            .unwrap_or(Value::x(width.max(1)))
    }

    /// Type mark of the generic as recorded into `const_types`/`ParamIr.ty`
    /// so a use recovers its signedness: record type name, else bare name.
    fn generic_type_mark_name(&self, type_mark: Option<&SyntaxNode>) -> Option<String> {
        let rec_ty = type_mark
            .as_ref()
            .and_then(|tm| self.as_record(&self.kw(tm)));
        rec_ty.clone().or_else(|| {
            type_mark
                .as_ref()
                .map(|tm| {
                    self.kw(tm)
                        .rsplit('.')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                })
                .filter(|tn| !tn.is_empty())
        })
    }

    /// Array dims of a multidimensional generic: from its own decl
    /// constraint, a constrained constant named as default, or the
    /// aggregate's shape (`'length(d)` must fold without the actual's type).
    fn generic_dims(
        &mut self,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        default: Option<&SyntaxNode>,
        def: &Value,
    ) -> (OptDims, Option<Vec<bool>>) {
        let mut gen_dims: OptDims = None;
        let mut gen_dirs: Option<Vec<bool>> = None;
        if let (Some(tm), Some(c)) = (type_mark, constraint) {
            let tn = self
                .kw(tm)
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(
                self.types.get(&tn),
                Some(TypeInfo::Array { .. } | TypeInfo::Vector { .. })
            ) && !self.text(c).contains("<>")
            {
                let cd = self.constraint_dims(c);
                if !cd.is_empty() {
                    gen_dims = Some(cd);
                    gen_dirs = Some(self.constraint_dirs(c));
                }
            }
        }
        if gen_dims.is_none() {
            if let Some(d) = default {
                match d.kind() {
                    SyntaxKind::Name => {
                        let dn = self
                            .kw(d)
                            .rsplit('.')
                            .next()
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        gen_dims = self.obj_dims.get(&dn).cloned();
                    }
                    SyntaxKind::Aggregate => {
                        let ad = self.aggregate_dims(d);
                        if ad.len() > 1 {
                            gen_dims = Some(ad);
                        }
                    }
                    // Literal default on an unconstrained array type: the
                    // packed value carries the shape (`G_F : string := ""`
                    // folds `'length` to 0, closing file-name branches).
                    _ => gen_dims = self.dims_from_init(type_mark, Some(d), def),
                }
            }
        }
        (gen_dims, gen_dirs)
    }

    /// Register each declared generic name in `consts` with `def` (or its
    /// override), record its type/dims maps, and return `ParamIr` triples.
    #[allow(clippy::too_many_arguments)]
    fn register_generic_names(
        &mut self,
        names: &[String],
        d: &SyntaxNode,
        type_mark: Option<&SyntaxNode>,
        def: &Value,
        gen_ty: &Option<String>,
        gen_dims: &OptDims,
        gen_dirs: &Option<Vec<bool>>,
        overrides: &HashMap<String, Value>,
    ) -> Vec<(String, Value, Option<String>)> {
        let mut out = Vec::new();
        for n in names {
            let key = n.to_ascii_lowercase();
            let val = overrides.get(&key).cloned().unwrap_or_else(|| def.clone());
            Rc::make_mut(&mut self.consts).insert(key.clone(), val.clone());
            if !val.is_known() {
                // Insert-only marker: instance contexts re-lower the same
                // generic with a known value, and the suppression check
                // gates on the const being unknown right now, so stale
                // entries from other contexts stay harmless.
                self.per_instance_names.insert(key.clone());
            }
            let status = if val.is_known() { "ok" } else { "unset" };
            self.dump_const(n, "generic", d.span(), status, &val);
            if let Some(tn) = gen_ty {
                self.const_types.insert(key.clone(), tn.clone());
            }
            if let Some(gd) = gen_dims {
                // Default-derived dims describe the default's shape only
                // while the generic keeps it: an override may bind a
                // differently shaped actual (values carry no shape), and
                // a wrong dims entry would fold `'length(d)` to a wrong
                // number instead of X.
                if !overrides.contains_key(&key) {
                    self.obj_dims.insert(key.clone(), gd.clone());
                    if let Some(dirs) = gen_dirs {
                        self.obj_asc.insert(key.clone(), dirs.clone());
                    }
                }
            }
            if overrides.contains_key(&key) {
                self.apply_generic_override_dims(&key, type_mark, &val);
            }
            out.push((n.clone(), val, gen_ty.clone()));
        }
        out
    }

    /// An overridden generic: fold dims from the actual's packed value;
    /// an unknown-shaped actual clears any stale default-derived entry.
    fn apply_generic_override_dims(
        &mut self,
        key: &str,
        type_mark: Option<&SyntaxNode>,
        val: &Value,
    ) {
        match self.dims_from_init(type_mark, None, val) {
            Some(dims) => {
                // Value-shape dims address MSB-first direct (see
                // `set_obj_dims_from_init`).
                self.obj_asc.insert(key.to_string(), vec![true; dims.len()]);
                self.obj_dims.insert(key.to_string(), dims);
            }
            None => {
                self.obj_dims.remove(key);
                self.obj_asc.remove(key);
            }
        }
    }

    pub(super) fn lower_port_clause(&mut self, module: &mut ModuleIr, p: &SyntaxNode) {
        for d in real_children(p)
            .into_iter()
            .filter(|k| k.kind() == SyntaxKind::PortDecl)
        {
            let dk = real_children(&d);
            let (names, mode, type_mark, constraint) = self.port_decl_parts(&dk);
            // Port default (`:= expr` after the type mark): const-eval it into
            // the port signal's init, so an unconnected (`open`) in-port still
            // gets its default value at elaboration.
            let init_v = self.port_default_value(&dk);
            let span = d.span();
            let (width, signed, mem, real) = match &type_mark {
                Some(tm) => self.resolve_type(tm, constraint.as_ref(), span),
                None => (1, false, None, false),
            };
            let width = self.mem_row_width(type_mark.as_ref(), width);
            let (dir, kind) = match mode.as_str() {
                "out" | "buffer" => (Dir::Out, SigKind::Output),
                "inout" => (Dir::Inout, SigKind::Inout),
                _ => (Dir::In, SigKind::Input),
            };
            // Real ports keep SigKind::Real: the kernel's real/integer conversion keys on the kind.
            let kind = if real { SigKind::Real } else { kind };
            for n in &names {
                let id = module.signals.len() as SigId;
                self.port_shape_maps(module, id, n, type_mark.as_ref(), constraint.as_ref(), mem);
                module.signals.push(SignalIr {
                    name: n.clone(),
                    width,
                    kind,
                    init: init_v.clone(),
                    mem,
                    signed,
                });
                if let Some(d) = mem {
                    self.mems.insert(id, d);
                }
                self.sig_signed.insert(id, signed);
                self.sig_width.insert(id, width);
                self.record_obj_shape(id, type_mark.as_ref(), constraint.as_ref());
                // Block-header ports must be visible to the block body (entity
                // ports get their names map rebuilt by lower_architecture, but
                // a block header adds signals mid-body).
                self.names.insert(n.clone(), id);
                module.ports.push(PortIr {
                    name: n.clone(),
                    dir,
                    sig: id,
                });
            }
        }
    }

    /// Names, mode, type mark, and constraint of one port declaration.
    fn port_decl_parts(
        &self,
        dk: &[SyntaxNode],
    ) -> (Vec<String>, String, Option<SyntaxNode>, Option<SyntaxNode>) {
        let mut names = Vec::new();
        let mut mode = "in".to_string();
        let mut type_mark = None;
        let mut constraint = None;
        for k in dk {
            match k.kind() {
                // Mode keywords (`in`/`out`/…) are keyword tokens (Ident),
                // not Name nodes — check them here or every port stays `in`.
                SyntaxKind::Ident => {
                    let t = self.kw(k);
                    if matches!(t.as_str(), "in" | "out" | "inout" | "buffer") {
                        mode = t;
                    }
                }
                SyntaxKind::Name => names.push(self.text(k)),
                SyntaxKind::Range => constraint = Some(k.clone()),
                _ => {}
            }
        }
        // The type mark is the first Name child after the ':' punct
        // (skipping a `view V of` prefix).
        if let Some(pos) = dk
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")
        {
            type_mark = self.iface_type_mark(&dk[pos + 1..]).cloned();
            // Port names are Name children before the ':'.
            names = dk[..pos]
                .iter()
                .filter(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k))
                .collect();
            // ...but the mode keyword was also before ':' and is an Ident, not a Name.
        }
        (names, mode, type_mark, constraint)
    }

    /// The port default: the first expression node after the `:=` punct
    /// pair, const-evaled (`None` when the declaration has no default).
    fn port_default_value(&mut self, dk: &[SyntaxNode]) -> Option<Value> {
        // The parser keeps `:=` as two single-char puncts, and the default
        // may itself be a bare name (`:= G_FROM`) — anchor on the punct
        // pair; the type mark precedes it and cannot shadow it.
        dk.windows(2)
            .position(|w| {
                w[0].kind() == SyntaxKind::Punct
                    && self.text(&w[0]) == ":"
                    && w[1].kind() == SyntaxKind::Punct
                    && self.text(&w[1]) == "="
            })
            .and_then(|pos| dk[pos + 2..].iter().find(|k| is_expr_node(k.kind())))
            .and_then(|e| {
                let ex = self.lower_expr(e, &self.consts.clone());
                self.ce(&ex)
            })
    }

    /// Per-signal maps for one port: unconstrained-array marking, then
    /// record/elem-record/array-dims shape maps from the type mark.
    fn port_shape_maps(
        &mut self,
        module: &mut ModuleIr,
        id: SigId,
        name: &str,
        type_mark: Option<&SyntaxNode>,
        constraint: Option<&SyntaxNode>,
        mem: Option<usize>,
    ) {
        if constraint.is_none()
            && (mem.is_some()
                || type_mark.as_ref().is_some_and(|tm| {
                    UNCON_VECTOR_TYPES.contains(&self.text(tm).to_ascii_lowercase().as_str())
                }))
        {
            self.uncon_ports.insert(id);
        }
        if let Some(tm) = type_mark {
            let tn = self.text(tm).to_ascii_lowercase();
            if let Some(rn) = self.as_record(&tn) {
                self.sig_rec.insert(id, rn.clone());
                module
                    .real_ranges
                    .insert(name.to_string(), self.record_real_ranges(&rn));
            }
            if let Some(en) = self.as_elem_record(&tn) {
                self.sig_elem_rec.insert(id, en);
                self.sig_arr_type.insert(id, tn.clone());
            }
            if let Some(TypeInfo::Array { dims, .. }) = self.types.get(&tn) {
                if !dims.is_empty() {
                    let d = match constraint {
                        Some(c) => self.constraint_dims(c),
                        None => dims.clone(),
                    };
                    self.sig_dims.insert(id, d);
                } else if let Some(td) = self.type_dims.get(&tn).cloned() {
                    // Vector subtype carrying its own range
                    // (`subtype r is slv(0 to W-1)`).
                    self.sig_dims.insert(id, td);
                } else if let Some(c) = constraint {
                    // Unconstrained array base with an inline object
                    // constraint: the dims belong to the object (see
                    // the signal-decl site for the 1-D caveat).
                    if !self.text(c).contains("<>") {
                        let cd = self.constraint_dims(c);
                        if !cd.is_empty() {
                            self.set_sig_dims_from_constraint(id, cd, name);
                        }
                    }
                }
            } else if let Some(td) = self.type_dims.get(&tn).cloned() {
                self.sig_dims.insert(id, td);
            }
        }
    }
}
