//! Architecture and concurrent-statement lowering: the architecture module, generate for/if/case, blocks, instance instantiation, and concurrent signal assignment dispatch.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

mod gen;
mod gen_defer;

use super::*;

impl<'a> Lower<'a> {
    /// Lower an architecture body onto its entity's module. Returns false
    /// (without emitting a diagnostic) when the entity is not in `entities` —
    /// the caller either defers the architecture or reports E0401 via
    /// [`Lower::err_unknown_entity`].
    /// Lower an architecture body. On success the body is attached to a
    /// per-architecture variant module `entity/arch` (pushed to `modules`)
    /// and the function returns `(entity, arch)`; the plain entity module gets
    /// the default architecture's body afterwards (see `apply_default_archs`).
    /// Returns None when the entity is unknown (caller defers or errors).
    pub(super) fn lower_architecture(
        &mut self,
        a: &SyntaxNode,
        modules: &mut Vec<ModuleIr>,
        entities: &HashMap<String, usize>,
    ) -> Option<(String, String)> {
        let kids = real_children(a);
        let arch_ent = arch_entity(a, self.db);
        let entity_name = arch_ent
            .as_ref()
            .map(|(_, s)| s.clone())
            .unwrap_or_default();
        let midx = *entities.get(&entity_name)?;
        let disp = self.arch_display_name(&entity_name);
        let arch_name = self.arch_name_of(&kids);
        let mut module_owned =
            self.prep_arch_module(modules, midx, &disp, &arch_name, &entity_name);
        let module = &mut module_owned;
        let (decls, stmts) = self.arch_decl_stmt_split(&kids);
        // Start from the entity declarative part's aliases (an architecture
        // sees the entity's declarative region, LRM 1076 §1.2), then add the
        // architecture's own.
        self.aliases.clear();
        self.alias_rec.clear();
        if let Some(m) = self.entity_maps.get(&entity_name) {
            self.aliases.extend(m.aliases.clone());
            self.alias_rec.extend(m.alias_rec.clone());
        }
        self.pre_register_fn_stubs(&decls);
        let config_specs = self.lower_arch_decls(module, &decls);
        self.rebuild_arch_names(module);
        let mut proc_idx = 0;
        for s in &stmts {
            self.lower_conc_stmt(module, s, &mut proc_idx);
        }
        // Protected-type methods + ctors lowered from arch-level type bodies.
        module.functions.append(&mut self.pending_funcs);
        // Runtime-slot constants (function-call initializers): their t=0
        // init process, after all processes are lowered so pending ids are
        // complete.
        self.flush_runtime_const_inits(module);
        self.apply_config_specs(module, &config_specs);
        module_owned.sig_dims_debug = Some(self.sig_dims.clone());
        module_owned.proc_dyn_locals = std::mem::take(&mut self.proc_dyn_locals);
        self.store_sig_dims(&mut module_owned);
        modules.push(module_owned);
        Some((disp, arch_name))
    }

    /// The architecture's own name: the second Ident of the architecture
    /// node (`architecture NAME of ENTITY is`).
    fn arch_name_of(&self, kids: &[SyntaxNode]) -> String {
        kids.iter()
            .filter(|k| k.kind() == SyntaxKind::Ident)
            .nth(1)
            .map(|k| self.text(k).to_ascii_lowercase())
            .unwrap_or_default()
    }

    /// Clone the entity's module for re-lowering as this architecture:
    /// rename it, rebuild the name→signal map, and install the entity's
    /// scope tables (maps and generics).
    fn prep_arch_module(
        &mut self,
        modules: &[ModuleIr],
        midx: usize,
        disp: &str,
        arch_name: &str,
        entity_name: &str,
    ) -> ModuleIr {
        // Variant re-lowering: name the arch module after the variant entity.
        let mut module_owned = modules[midx].clone();
        module_owned.name = format!("{disp}/{arch_name}");
        self.cur_scope = module_owned.name.clone();
        self.names = module_owned
            .signals
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.clone(), i as SigId))
            .collect();
        self.install_entity_maps(entity_name);
        self.restore_arch_generics(modules, midx);
        module_owned
    }

    /// Kids of the architecture split at `begin`: declarative items before
    /// it, concurrent statements after.
    fn arch_decl_stmt_split<'k>(
        &self,
        kids: &'k [SyntaxNode],
    ) -> (Vec<&'k SyntaxNode>, Vec<&'k SyntaxNode>) {
        let begin_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "begin");
        match begin_pos {
            Some(b) => (kids[..b].iter().collect(), kids[b + 1..].iter().collect()),
            None => (kids.iter().collect(), Vec::new()),
        }
    }

    /// Variant re-lowering: name the arch module after the variant entity.
    fn arch_display_name(&self, entity_name: &str) -> String {
        self.variant
            .as_ref()
            .filter(|v| v.entity == entity_name.to_ascii_lowercase())
            .map(|v| format!("{}{}", entity_name.to_ascii_lowercase(), v.suffix))
            .unwrap_or_else(|| entity_name.to_string())
    }

    /// Entity generics are constants in the architecture (also when the
    /// architecture was deferred to a pending pass with a fresh scope).
    /// A generic's type name is restored into `const_types` so
    /// `G_PARAM.field` selects resolve out-of-file and a signed-integer
    /// generic keeps its signedness at use sites (the record's
    /// `TypeInfo` arrives via the entity's context clauses above).
    fn restore_arch_generics(&mut self, modules: &[ModuleIr], midx: usize) {
        for prm in &modules[midx].params {
            let key = prm.name.to_ascii_lowercase();
            Rc::make_mut(&mut self.consts)
                .entry(key.clone())
                .or_insert_with(|| prm.default.clone());
            // Mirror the per-instance marker (see `lower_generic_decls`):
            // this path restores the entity's generics into a fresh Lower
            // for an out-of-file architecture, so without it the suppression
            // never sees the unbound formals.
            if self.consts.get(&key).is_some_and(|v| !v.is_known()) {
                self.per_instance_names.insert(key.clone());
            }
            if let Some(ty) = &prm.ty {
                self.const_types.entry(key).or_insert_with(|| ty.clone());
            }
        }
    }

    /// Pre-register function stubs: a recursive call inside a body (or a
    /// forward reference to a later-declared sibling) must lower as a
    /// call, not as an index of the function-name result slot. Real
    /// bodies overwrite the stub in lower_function_decl (same mechanism
    /// as process-local functions).
    fn pre_register_fn_stubs(&mut self, decls: &[&SyntaxNode]) {
        for d in decls {
            if d.kind() == SyntaxKind::Function {
                if let Some(stub) = self.subprogram_stub(d) {
                    self.register_unit_func(stub);
                }
            }
        }
    }

    /// The architecture's declarative part: lower each item, arming the
    /// hidden-signal allocator per item (declarations push directly into
    /// `module.signals`, so the base moves between items), and collect
    /// configuration specifications (`for label : comp use …;`) for the
    /// instance rebinding pass.
    fn lower_arch_decls<'d>(
        &mut self,
        module: &mut ModuleIr,
        decls: &[&'d SyntaxNode],
    ) -> Vec<&'d SyntaxNode> {
        let mut config_specs: Vec<&SyntaxNode> = Vec::new();
        for d in decls {
            self.extra_base = module.signals.len();
            self.extra_signals.clear();
            match d.kind() {
                SyntaxKind::SignalDecl => self.lower_signal_decl(module, d),
                SyntaxKind::ConstantDecl => {
                    self.lower_constant_decl(Some(module), d);
                    self.materialize_const(module, d);
                }
                SyntaxKind::VariableDecl => self.lower_signal_decl(module, d), // rare at arch level
                SyntaxKind::TypeDecl => self.lower_type_decl(d),
                SyntaxKind::SubtypeDecl => self.lower_subtype_decl(d),
                SyntaxKind::ViewDecl => self.lower_view_decl(d),
                SyntaxKind::ComponentDecl => {} // components resolve to entities by name
                SyntaxKind::Function => self.lower_function_decl(module, d),
                SyntaxKind::AliasDecl => self.lower_alias_decl(d),
                SyntaxKind::AttrDecl => {
                    self.register_attr_decl(d);
                }
                SyntaxKind::UseClause => self.merge_use_clause(d),
                SyntaxKind::PackageInst => self.register_package_inst(d),
                SyntaxKind::FileDecl => self.lower_file_decl(d),
                // Configuration specification: `for label : comp use ...;`
                SyntaxKind::ForSpec => config_specs.push(d),
                _ => {}
            }
            for sig in self.extra_signals.drain(..) {
                module.signals.push(sig);
            }
            self.extra_base = module.signals.len();
        }
        config_specs
    }

    /// Rebuild the name→signal map after the declarative pass added signals,
    /// and re-apply whole-signal aliases on top.
    fn rebuild_arch_names(&mut self, module: &ModuleIr) {
        self.names = module
            .signals
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.clone(), i as SigId))
            .collect();
        for (n, a) in &self.aliases {
            if let Expr::Sig(id) = a {
                self.names.insert(n.clone(), *id);
            }
        }
    }

    /// Configuration specifications rebind the matching instance label.
    fn apply_config_specs(&mut self, module: &mut ModuleIr, specs: &[&SyntaxNode]) {
        for fs in specs {
            let fk = real_children(fs);
            let Some(label) = fk
                .iter()
                .find(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k))
            else {
                continue;
            };
            let Some(use_pos) = fk
                .iter()
                .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "use")
            else {
                continue;
            };
            let binding = self.lower_binding_kids(&fk[use_pos + 1..]);
            for inst in &mut module.instances {
                // A generate-unrolled instance's name carries its generate
                // path (`lane_gen(0).u_lane`); the spec's label matches the
                // full name or the bare instance label.
                let bare = inst.name.rsplit('.').next().unwrap_or(&inst.name);
                if inst.name.eq_ignore_ascii_case(&label) || bare.eq_ignore_ascii_case(&label) {
                    self.apply_binding(inst, &binding, fs.span());
                }
            }
        }
    }

    /// Lower one concurrent statement (architecture body, block, or generate
    /// body — generate unrolls and re-enters here per iteration/branch).
    pub(super) fn lower_conc_stmt(
        &mut self,
        module: &mut ModuleIr,
        s: &SyntaxNode,
        proc_idx: &mut usize,
    ) {
        // Arm the hidden-signal allocator for this statement (declarations
        // inside generate/block bodies push into `module.signals` directly, so
        // the id base must be re-captured per statement).
        self.extra_base = module.signals.len();
        self.extra_signals.clear();
        match s.kind() {
            SyntaxKind::Process => {
                let p = self.lower_process(module, s, *proc_idx);
                *proc_idx += 1;
                module.processes.push(p);
            }
            SyntaxKind::ConcAssign => match self.lower_conc_assign(s, *proc_idx) {
                Some(ConcOut::Assign(a)) => module.assigns.push(a),
                Some(ConcOut::Assigns(as_)) => module.assigns.extend(as_),
                Some(ConcOut::Proc(p)) => {
                    module.processes.push(p);
                    *proc_idx += 1;
                }
                None => {}
            },
            SyntaxKind::SelectedAssign => {
                if let Some(a) = self.lower_selected_assign(s) {
                    module.assigns.push(a);
                }
            }
            SyntaxKind::Inst => {
                if let Some(mut i) = self.lower_inst(s) {
                    if i.name.is_empty() {
                        i.name = format!("inst{}", self.inst_count);
                        self.inst_count += 1;
                    }
                    if !self.gen_path.is_empty() {
                        i.name = format!("{}.{}", self.gen_path.join("."), i.name);
                    }
                    module.instances.push(i);
                }
            }
            SyntaxKind::AssertStmt => {
                // Concurrent assert → always-process sensitive to the
                // condition's signals; body is the sequential assert.
                let p = self.lower_conc_assert(s, *proc_idx);
                *proc_idx += 1;
                module.processes.push(p);
            }
            SyntaxKind::GenFor => self.lower_gen_for(module, s, proc_idx),
            SyntaxKind::GenIf => self.lower_gen_if(module, s, proc_idx),
            SyntaxKind::GenCase => self.lower_gen_case(module, s, proc_idx),
            SyntaxKind::Block => self.lower_block(module, s, proc_idx),
            _ => {}
        }
        for sig in self.extra_signals.drain(..) {
            module.signals.push(sig);
        }
        self.extra_base = module.signals.len();
    }

    /// Lower declarative items + concurrent statements in a NEW lexical scope
    /// (blocks and generate alternatives, LRM 11.2): a block-local signal
    /// SHADOWS an outer declaration of the same name instead of being dropped
    /// by the duplicate guard, and is invisible after the scope ends. The
    /// declarations still become signals/constants of the enclosing module —
    /// only the name bindings are scoped.
    pub(super) fn lower_scoped(
        &mut self,
        module: &mut ModuleIr,
        decls: &[SyntaxNode],
        stmts: &[SyntaxNode],
        proc_idx: &mut usize,
    ) {
        let saved = std::mem::take(&mut self.names);
        self.names_stack.push(saved);
        // Block/generate declarations are lexically scoped (LRM 11.2): a
        // block-local `CONSTANT C_DATA_WIDTH : positive := 1;` must not
        // shadow the enclosing architecture's same-named constant for the
        // statements lowered *after* the block, so snapshot the const map
        // and restore it when the scope ends.
        let saved_consts = self.consts.clone();
        self.lower_gen_decls(module, decls, false);
        for st in stmts {
            self.lower_conc_stmt(module, st, proc_idx);
        }
        self.consts = saved_consts;
        self.names = self.names_stack.pop().unwrap_or_default();
    }

    /// `block [is] decls begin stmts end block;` — decls and statements are
    /// lowered into the enclosing module; the declarations are lexically
    /// scoped to the block (see `lower_scoped`).
    pub(super) fn lower_block(
        &mut self,
        module: &mut ModuleIr,
        s: &SyntaxNode,
        proc_idx: &mut usize,
    ) {
        let kids = real_children(s);
        let (decls, stmts) = self.gen_body(&kids);
        // Block-header ports are handled by the PortClause arm in
        // lower_gen_decls: they become signals of the enclosing module.
        self.lower_scoped(module, &decls, &stmts, proc_idx);
    }

    /// E0401 for an architecture naming an entity that is unknown design-wide:
    /// the caret points at the entity name itself (not the whole architecture
    /// node), with a did-you-mean help when a known entity name is close.
    pub(super) fn err_unknown_entity(&mut self, a: &SyntaxNode, candidates: &[String]) {
        let arch_ent = arch_entity(a, self.db);
        let entity_name = arch_ent
            .as_ref()
            .map(|(_, s)| s.clone())
            .unwrap_or_default();
        let span = arch_ent
            .as_ref()
            .map(|(n, _)| n.span())
            .unwrap_or_else(|| a.span());
        let help =
            did_you_mean(&entity_name, candidates.iter()).map(|s| format!("did you mean '{s}'?"));
        self.diags.push(Diagnostic {
            code: "E0401",
            severity: Severity::Error,
            span: Some(span),
            message: format!("architecture for unknown entity '{entity_name}'"),
            help,
        });
    }

    pub(super) fn lower_inst(&mut self, s: &SyntaxNode) -> Option<InstIr> {
        let kids = real_children(s);
        // Instance label: `u :` — an Ident child right before the `:` punct
        // (the parser wraps `label :` into the Inst node).
        let label = self.inst_label(&kids);
        // `label : configuration lib.cfg ...` — the unit is a configuration.
        let is_config = kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "configuration");
        // `entity lib.unit(arch)` parses as Call(Name "lib.unit", "(", Name
        // "arch", ")"); without an arch it is a plain Name child.
        let (unit_text, arch) = self.inst_target_unit(&kids)?;
        // `entity work.counter` — drop the library prefix; the unit name is
        // the last selected component. With `(arch)`, select the `unit/arch`
        // variant module (see lower_architecture). A `configuration work.cfg`
        // instantiation resolves through the design-wide configuration map.
        let unit = unit_text.rsplit('.').next().unwrap_or("").to_string();
        let (name, config) = self.inst_config_name(&kids, s, &unit, arch, is_config);
        let mut param_overrides = Vec::new();
        let mut conns = Vec::new();
        let mut in_generic = false;
        for k in &kids {
            match k.kind() {
                SyntaxKind::Ident => {
                    let w = self.kw(k);
                    if w == "generic" {
                        in_generic = true;
                    } else if w == "port" {
                        in_generic = false;
                    }
                }
                SyntaxKind::PortConn => {
                    self.inst_conn(k, in_generic, &mut param_overrides, &mut conns)
                }
                _ => {}
            }
        }
        Some(InstIr {
            module: name,
            name: label.unwrap_or_default(),
            param_overrides,
            conns,
            config,
            at: Some(crate::debug::span_loc(s.span(), self.db)),
        })
    }

    /// Instance label of an instantiation: `u :` — an Ident child right
    /// before the `:` punct (the parser wraps `label :` into the Inst node).
    fn inst_label(&self, kids: &[SyntaxNode]) -> Option<String> {
        kids.iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")
            .and_then(|p| p.checked_sub(1).and_then(|i| kids.get(i)))
            .filter(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.text(k))
    }

    /// Instantiated unit and (optional) architecture name.
    /// `entity lib.unit(arch)` parses as Call(Name "lib.unit", "(", Name
    /// "arch", ")"); without an arch it is a plain Name child. `None` when
    /// the node carries neither form.
    fn inst_target_unit(&self, kids: &[SyntaxNode]) -> Option<(String, Option<String>)> {
        match kids.iter().find(|k| k.kind() == SyntaxKind::Call) {
            Some(call) => {
                let ck = real_children(call);
                let un = ck
                    .iter()
                    .find(|k| k.kind() == SyntaxKind::Name)
                    .map(|k| self.text(k))?;
                let arch = ck
                    .iter()
                    .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "(")
                    .and_then(|p| ck.get(p + 1))
                    .filter(|k| k.kind() == SyntaxKind::Name)
                    .map(|k| self.text(k).to_ascii_lowercase());
                Some((un, arch))
            }
            None => {
                let un = kids
                    .iter()
                    .find(|k| k.kind() == SyntaxKind::Name)
                    .map(|k| self.text(k))?;
                Some((un, None))
            }
        }
    }

    /// Resolved module name of the instantiation and its configuration key.
    /// `entity work.counter` — drop the library prefix; the unit name is
    /// the last selected component. With `(arch)`, select the `unit/arch`
    /// variant module (see lower_architecture). A `configuration work.cfg`
    /// instantiation resolves through the design-wide configuration map.
    fn inst_config_name(
        &mut self,
        kids: &[SyntaxNode],
        s: &SyntaxNode,
        unit: &str,
        arch: Option<String>,
        is_config: bool,
    ) -> (String, Option<String>) {
        let mut config = None;
        let name = if is_config {
            let key = unit.to_ascii_lowercase();
            match self.cfgs.get(&key).cloned() {
                Some(cfg) => {
                    config = Some(key);
                    match &cfg.arch {
                        Some(a) => format!("{}/{}", cfg.entity, a),
                        None => cfg.entity.clone(),
                    }
                }
                None => {
                    self.err(
                        kids.iter()
                            .find(|k| k.kind() == SyntaxKind::Name)
                            .map(|k| k.span())
                            .unwrap_or(s.span()),
                        format!("unknown configuration '{unit}'"),
                    );
                    unit.to_string()
                }
            }
        } else {
            match arch {
                Some(a) => format!("{unit}/{a}"),
                None => unit.to_string(),
            }
        };
        (name, config)
    }

    /// One port/generic map association of an instantiation: extract the
    /// (optional) formal name and the actual expression, fold generic
    /// actuals, and push onto the instance's connections or parameter
    /// overrides.
    fn inst_conn(
        &mut self,
        k: &SyntaxNode,
        in_generic: bool,
        param_overrides: &mut Vec<(Option<String>, Expr)>,
        conns: &mut Vec<Conn>,
    ) {
        let ck = real_children(k);
        // A `=>` arrow marks a named association; in a positional
        // one the leading Name is the actual itself, not a formal —
        // treating it as a formal would drop the connection.
        let name_pos = self.assoc_formal(&ck);
        // Indexed formal `i_data(0) => x`: keep the full text including
        // the index so elaboration can connect the right element. The
        // base name (before `(`) is what matches the port at elaboration.
        let assoc_name = name_pos.map(|i| {
            let t = self.text(&ck[i]);
            t.rsplit('.').next().unwrap_or(t.as_str()).to_string()
        });
        let expr = ck
            .iter()
            .enumerate()
            .rev()
            .find(|(i, c)| Some(*i) != name_pos && is_expr_node(c.kind()))
            .map(|(_, c)| c);
        let Some(e) = expr else { return };
        let mut ex = self.lower_expr(e, &self.consts.clone());
        if in_generic {
            ex = self.fold_generic_actual(ex);
        }
        match (assoc_name, in_generic) {
            (Some(n), true) => param_overrides.push((Some(n), ex)),
            (Some(n), false) => conns.push(Conn::Named(n, ex)),
            // Positional generic actuals bind to the target's
            // generics in declaration order; the name is
            // resolved at elaboration, where the entity's
            // parameter list is visible
            // (resolve_positional_params).
            (None, true) => param_overrides.push((None, ex)),
            (None, false) => conns.push(Conn::Positional(ex)),
        }
    }
}
