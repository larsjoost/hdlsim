//! Per-instance flattening: the `Flat::instantiate` recursion, port
//! connection resolution (`.name` shorthand, `.*` wildcards), and VHDL
//! configuration block bindings. Split out of `elab.rs` to keep it at its
//! standards baseline.

use super::*;

use std::sync::Arc;

impl Flat {
    /// Instantiate one module. `conns` are the parent's port connections.
    /// Returns the signal map (module sig id → flat sig id) for this instance.
    // Elaboration threading: design + parent scope + per-kind connection
    // lists; a params struct would just relocate the same fields.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn instantiate(
        &mut self,
        design: &Design,
        mod_id: usize,
        parent_scope: ScopeId,
        prefix: &str,
        params: &HashMap<String, Value>,
        conns: &[Conn],
        cfg: Option<&str>,
    ) -> Result<Vec<FlatSigId>, ElabError> {
        let m = &design.modules[mod_id];
        // A configuration bound to this instance rewrites the child instance
        // list (block configurations) before recursion.
        let child_instances: Vec<InstIr> = match cfg.and_then(|c| design.configurations.get(c)) {
            Some(c) => apply_config_blocks(c, &m.instances),
            None => m.instances.clone(),
        };
        let where_ = if prefix.is_empty() {
            m.name.clone()
        } else {
            prefix.to_string()
        };
        if crate::debug::TRACE_ELAB.load(std::sync::atomic::Ordering::Relaxed) {
            eprintln!("[elab] {where_} : module '{}'", m.name);
        }

        // Resolve parameters: defaults overridden by `params`.
        let mut param_vals: HashMap<String, Value> = HashMap::new();
        for p in &m.params {
            let v = params
                .get(&p.name)
                .cloned()
                .unwrap_or_else(|| p.default.clone());
            param_vals.insert(p.name.clone(), v);
        }

        let scope = self.new_scope(&m.name, Some(parent_scope));

        let mut map = self.flat_child_signals(m, prefix, scope);
        self.connect_ports(m, conns, scope, &where_, &mut map);
        self.lower_processes(m, prefix, &map);
        self.lower_assigns(m, &map);
        self.lower_functions(m);
        self.instantiate_children(
            design,
            m,
            &child_instances,
            prefix,
            scope,
            &param_vals,
            &map,
            &where_,
        )?;

        Ok(map)
    }

    /// Create flat signals for all non-port module signals. Port signals are
    /// not created here: they are aliased to (or bridged with) the parent's
    /// connection during port connection below. Returns the module-sig →
    /// flat-sig map, with placeholders for the port signals.
    fn flat_child_signals(&mut self, m: &ModuleIr, prefix: &str, scope: ScopeId) -> Vec<FlatSigId> {
        let port_sigs: std::collections::HashSet<usize> =
            m.ports.iter().map(|p| p.sig as usize).collect();
        let mut map: Vec<FlatSigId> = Vec::with_capacity(m.signals.len());
        for (i, s) in m.signals.iter().enumerate() {
            if port_sigs.contains(&i) {
                map.push(FlatSigId::MAX); // placeholder, filled by port connection
                continue;
            }
            let name = if prefix.is_empty() {
                s.name.clone()
            } else {
                format!("{}.{}", prefix, s.name)
            };
            let id = self.new_sig(name, s.width, s.kind, s.init.clone(), scope, s.signed);
            self.signals[id as usize].mem = s.mem;
            // Real-typed record fields decode as IEEE-754 in the simulator.
            if let Some(r) = m.real_ranges.get(&s.name) {
                self.signals[id as usize].real_ranges = r.clone();
            }
            map.push(id);
        }
        map
    }

    /// Connect ports. `conns` are already remapped to flat (parent) signal
    /// ids by the caller, so they must NOT be remapped through the child map.
    fn connect_ports(
        &mut self,
        m: &ModuleIr,
        conns: &[Conn],
        scope: ScopeId,
        where_: &str,
        map: &mut [FlatSigId],
    ) {
        for (i, port) in m.ports.iter().enumerate() {
            match conn_for(conns, &m.ports, i) {
                Some(expr) => {
                    let expr = expr.clone();
                    self.bind_connected_port(m, port, expr, scope, where_, map);
                }
                // Unassociated port (`open`, or omitted from the port map) —
                // legal VHDL/Verilog. Give the child a private signal,
                // initialised to the port's declared default when it has one;
                // out/inout ports simply stay undriven.
                None => {
                    let psig = &m.signals[port.sig as usize];
                    let imp_name = format!("{}.{}", where_, port.name);
                    // A real-typed port keeps SigKind::Real — the kernel's
                    // real/integer conversion keys on the kind (see
                    // `bind_connected_port`).
                    let kind = if psig.kind == SigKind::Real {
                        SigKind::Real
                    } else {
                        port_dir_kind(port.dir)
                    };
                    let imp = self.new_sig(
                        imp_name,
                        psig.width.max(1),
                        kind,
                        psig.init.clone(),
                        scope,
                        psig.signed,
                    );
                    self.signals[imp as usize].mem = psig.mem;
                    map[port.sig as usize] = imp;
                }
            }
        }
    }

    /// Default value of a field-slice port actual: `rec.field` where
    /// `rec` is a signal with a known init. Bounds must be literals (field
    /// splices are literal constants). None leaves the bridge's X default.
    fn slice_actual_init(&self, expr: &Expr, width: usize) -> Option<Value> {
        let Expr::Sel { e, msb, lsb } = expr else {
            return None;
        };
        let Expr::Sig(base) = &**e else {
            return None;
        };
        let init = self.signals[*base as usize].init.as_ref()?;
        let hi = const_bound(msb)?;
        let lo = const_bound(lsb)?;
        let (hi, lo) = if hi >= lo { (hi, lo) } else { (lo, hi) };
        let mut bits: Vec<u8> = Vec::with_capacity(width);
        for k in lo..=hi {
            bits.push(init.bit(k));
        }
        while bits.len() < width {
            bits.push(VX);
        }
        Some(Value::from_bits(bits))
    }

    /// A port with an actual: alias a plain signal actual (the child port
    /// *is* the parent signal); anything else bridges through an implicit
    /// port signal and a continuous assign in the port's direction. A
    /// literal actual on an out/inout port (e.g. an explicit `open`) is not
    /// an lvalue: leave the port unconnected instead of assigning to it.
    fn bind_connected_port(
        &mut self,
        m: &ModuleIr,
        port: &PortIr,
        expr: Expr,
        scope: ScopeId,
        where_: &str,
        map: &mut [FlatSigId],
    ) {
        match (&expr, port.dir) {
            (Expr::Sig(ps), _) => {
                // Alias: the child port *is* the parent signal.
                map[port.sig as usize] = *ps;
            }
            _ => {
                let imp_name = format!("{}.{}", where_, port.name);
                // The hidden bridge signal inherits a real port's type
                // marker: `port_dir_kind` alone would make it an integer
                // object and the kernel's `convert_for_target` would
                // quantize every f64 actual to an integer.
                let psig = &m.signals[port.sig as usize];
                let kind = if psig.kind == SigKind::Real {
                    SigKind::Real
                } else {
                    port_dir_kind(port.dir)
                };
                // A simple (unconverted) association mirrors the actual in
                // both directions, so the bridge must START at the actual's
                // default value, not the port type's X default. A slice
                // actual (`q => rec.phase`) otherwise lends the bridge's X
                // init to the record field at the first settle wave,
                // clobbering the field's LRM default init before the
                // child's driver settles (designs assert on that transient).
                let init = self.slice_actual_init(&expr, psig.width.max(1));
                let imp = self.new_sig(imp_name, psig.width.max(1), kind, init, scope, psig.signed);
                // Record-typed port bridged by an expression: keep
                // the real-field layout for field selects.
                if let Some(r) = m.real_ranges.get(&m.signals[port.sig as usize].name) {
                    self.signals[imp as usize].real_ranges = r.clone();
                }
                map[port.sig as usize] = imp;
                match port.dir {
                    Dir::In => self.assigns.push(FlatAssign {
                        lhs: Expr::Sig(imp),
                        rhs: expr,
                    }),
                    Dir::Out | Dir::Inout => {
                        if !matches!(expr, Expr::Lit(_) | Expr::Real(_)) {
                            self.assigns.push(FlatAssign {
                                lhs: expr,
                                rhs: Expr::Sig(imp),
                            });
                        }
                    }
                }
            }
        }
    }

    /// Lower the module's processes into flat processes, remapping signal
    /// references through the instance map.
    fn lower_processes(&mut self, m: &ModuleIr, prefix: &str, map: &[FlatSigId]) {
        for p in &m.processes {
            let body = remap_stmt(&p.body, map);
            let sens = match &p.sens {
                Sens::List(es) => Sens::List(
                    es.iter()
                        .map(|e| Edge {
                            sig: map[e.sig as usize],
                            kind: e.kind,
                            iff: e.iff.as_ref().map(|c| remap_expr(c, map)),
                        })
                        .collect(),
                ),
                Sens::All => Sens::All,
            };
            self.procs.push(FlatProc {
                kind: p.kind,
                sens,
                body,
                label: p.label.clone(),
                origin: p.origin.clone(),
                scope: Self::proc_scope(prefix, &p.gen_scope),
                initial: p.initial,
            });
        }
    }

    /// Continuous assigns, remapped through the instance map.
    fn lower_assigns(&mut self, m: &ModuleIr, map: &[FlatSigId]) {
        for a in &m.assigns {
            self.assigns.push(FlatAssign {
                lhs: remap_expr(&a.lhs, map),
                rhs: remap_expr(&a.rhs, map),
            });
        }
    }

    /// Function bodies live in slot space (args then locals); the lowerer
    /// already emitted slot ids, so they are carried over unchanged.
    fn lower_functions(&mut self, m: &ModuleIr) {
        for f in &m.functions {
            // Slot 0 is the function name (return value), then args, then locals.
            let mut slots: Vec<usize> = vec![f.ret_width.max(1)];
            slots.extend(f.args.iter().map(|(_, w, _)| *w));
            let arg_ids: Vec<SigId> = (0..f.args.len() as SigId).collect();
            let local_base = f.args.len() as SigId;
            for l in &f.locals {
                slots.push(l.width);
            }
            // Function bodies live in slot space (args then locals); the lowerer
            // already emitted slot ids, so do NOT remap them through the module map.
            let body = Arc::new(f.body.clone());
            let _ = (arg_ids, local_base);
            self.functions.push(FlatFunc {
                name: f.name.clone(),
                ret_width: f.ret_width,
                arity: f.args.len(),
                slots,
                formal_types: f.args.iter().map(|(_, _, t)| t.clone()).collect(),
                arg_real_ranges: f.arg_real_ranges.clone(),
                defaults: f.defaults.clone(),
                modes: f.modes.clone(),
                hidden: f.hidden.clone(),
                dyn_locals: f.dyn_locals.clone(),
                body,
            });
        }
    }

    /// Elaborate the (possibly config-rewritten) child instances, recursively.
    // Elaboration threading: design + module + resolved child state; a
    // params struct would just relocate the same fields.
    #[allow(clippy::too_many_arguments)]
    fn instantiate_children(
        &mut self,
        design: &Design,
        m: &ModuleIr,
        child_instances: &[InstIr],
        prefix: &str,
        scope: ScopeId,
        param_vals: &HashMap<String, Value>,
        map: &[FlatSigId],
        where_: &str,
    ) -> Result<(), ElabError> {
        for inst in child_instances {
            let child_id =
                find_instance_target(&design.modules, &inst.module).ok_or_else(|| {
                    ElabError::UnknownUnit {
                        name: inst.module.clone(),
                        where_: where_.to_string(),
                    }
                })?;
            let child_prefix = if prefix.is_empty() {
                inst.name.clone()
            } else {
                format!("{}.{}", prefix, inst.name)
            };
            let child_params = bind_child_params(m, inst, map, param_vals);
            let ctx = format!("while elaborating instance '{child_prefix}' of '{where_}'");
            let child_conns: Vec<Conn> = self
                .resolve_conns(design, child_id, &inst.conns, map, m, &child_prefix, where_)
                .map_err(|e| ElabError::Message(e).in_context(ctx.clone()))?;
            self.instantiate(
                design,
                child_id,
                scope,
                &child_prefix,
                &child_params,
                &child_conns,
                inst.config.as_deref(),
            )
            .map_err(|e| e.in_context(ctx))?;
        }
        Ok(())
    }

    /// Expand `.name` shorthand and `.*` wildcards in an instance's port
    /// connections against the parent's visible signals (SV LRM 23.3.2.4):
    /// explicit connections win, everything else binds to the same-named
    /// signal — an unmatched port is an error.
    // One signature listing the expansion inputs; a params struct would just
    // relocate the same fields (same rationale as `instantiate` above).
    #[allow(clippy::too_many_arguments)]
    fn resolve_conns(
        &mut self,
        design: &Design,
        child_id: usize,
        conns: &[Conn],
        map: &[FlatSigId],
        parent: &ModuleIr,
        child_prefix: &str,
        where_: &str,
    ) -> Result<Vec<Conn>, String> {
        let has = |c: &Conn| matches!(c, Conn::ByName(_) | Conn::Wildcard);
        if !conns.iter().any(has) {
            return Ok(conns
                .iter()
                .map(|c| match c {
                    Conn::Named(n, e) => Conn::Named(n.clone(), remap_expr(e, map)),
                    Conn::Positional(e) => Conn::Positional(remap_expr(e, map)),
                    // Excluded by the `any` guard above; pass through unchanged.
                    Conn::ByName(_) | Conn::Wildcard => c.clone(),
                })
                .collect());
        }
        // Parent in-scope signal names → flat ids (the parent's own ports
        // alias their incoming nets, so they are in scope too).
        let by_name: HashMap<&str, FlatSigId> = parent
            .signals
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.as_str(), map[i]))
            .collect();
        let child = &design.modules[child_id];
        let mut out: Vec<Conn> = Vec::new();
        for c in conns {
            match c {
                Conn::ByName(n) => out.push(shorthand_conn(n, &by_name, where_)?),
                Conn::Wildcard => {
                    push_wildcard_conns(child, conns, &by_name, child_prefix, where_, &mut out)?
                }
                Conn::Named(n, e) => out.push(Conn::Named(n.clone(), remap_expr(e, map))),
                Conn::Positional(e) => out.push(Conn::Positional(remap_expr(e, map))),
            }
        }
        Ok(out)
    }
}

/// Parameter overrides as values where constant. Positional actuals (config
/// bindings can inject them after the pre-pass) bind to the child's
/// parameters in declaration order.
fn bind_child_params(
    m: &ModuleIr,
    inst: &InstIr,
    map: &[FlatSigId],
    base: &HashMap<String, Value>,
) -> HashMap<String, Value> {
    let mut child_params = base.clone();
    let mut pos = 0usize;
    for (pname, pexpr) in &inst.param_overrides {
        if pname.is_none() {
            pos += 1; // every positional actual consumes a formal slot
        }
        let e = remap_expr(pexpr, map);
        if let Expr::Lit(v) = e {
            match pname {
                Some(n) => {
                    child_params.insert(n.clone(), v);
                }
                None => {
                    if let Some(p) = m.params.get(pos - 1) {
                        child_params.insert(p.name.clone(), v);
                    }
                }
            }
        }
    }
    child_params
}

/// `.name` shorthand → a Named conn to the same-named parent signal.
fn shorthand_conn(
    n: &str,
    by_name: &HashMap<&str, FlatSigId>,
    where_: &str,
) -> Result<Conn, String> {
    let id = by_name.get(n).ok_or_else(|| {
        format!("{where_}: shorthand connection '.{n}' has no signal named '{n}'")
    })?;
    Ok(Conn::Named(n.to_string(), Expr::Sig(*id)))
}

/// `.*` → a Named conn for every port not already connected (explicitly by
/// name, or positionally); a port with no same-named signal in scope is an
/// error (SV LRM 23.3.2.4: "it shall be an error" without a matching name).
fn push_wildcard_conns(
    child: &ModuleIr,
    conns: &[Conn],
    by_name: &HashMap<&str, FlatSigId>,
    child_prefix: &str,
    where_: &str,
    out: &mut Vec<Conn>,
) -> Result<(), String> {
    let explicit: std::collections::HashSet<&str> = conns
        .iter()
        .filter_map(|c| match c {
            Conn::Named(n, _) => Some(n.as_str()),
            _ => None,
        })
        .collect();
    let positional = conns
        .iter()
        .filter(|c| matches!(c, Conn::Positional(_)))
        .count();
    for (pi, port) in child.ports.iter().enumerate() {
        if pi < positional || explicit.contains(port.name.as_str()) {
            continue;
        }
        let id = by_name.get(port.name.as_str()).ok_or_else(|| {
            format!(
                "{where_}: wildcard connection '.*' on '{child_prefix}': \
                 port '{}' has no matching signal in scope",
                port.name
            )
        })?;
        out.push(Conn::Named(port.name.clone(), Expr::Sig(*id)));
    }
    Ok(())
}

/// Apply one block binding to a matched instance: rewrite the bound unit
/// (entity/architecture, generic map, port map), or point the instance at
/// another configuration.
fn apply_binding(inst: &mut InstIr, blk: &crate::vhdl_lower::BlockCfg) {
    use crate::vhdl_lower::Binding;
    match &blk.binding {
        Binding::Entity {
            name,
            arch,
            generic_map,
            port_map,
        } => {
            inst.module = match arch {
                Some(a) => format!("{name}/{a}"),
                None => name.clone(),
            };
            inst.param_overrides.extend(generic_map.clone());
            if !port_map.is_empty() {
                inst.conns = port_map.clone();
            }
        }
        Binding::Configuration { name } => {
            inst.config = Some(name.clone());
        }
    }
}

/// Apply a configuration's block bindings to an instance list: `for label :
/// comp use ...`, `for all : comp use ...`, `for others : comp use ...`.
fn apply_config_blocks(cfg: &crate::vhdl_lower::ConfigIr, instances: &[InstIr]) -> Vec<InstIr> {
    let mut out: Vec<InstIr> = instances.to_vec();
    let mut named_matched: Vec<usize> = Vec::new();
    for blk in &cfg.blocks {
        if blk.others {
            continue; // after the named blocks
        }
        for (i, inst) in out.iter_mut().enumerate() {
            // A generate-unrolled instance's name carries its generate path
            // (`lane_gen(0).u_lane`); a block spec's label matches the full
            // name or the bare instance label.
            let bare = inst.name.rsplit('.').next().unwrap_or(&inst.name);
            let hit = if blk.all {
                true
            } else {
                !blk.path.is_empty()
                    && (blk.path[0].eq_ignore_ascii_case(&inst.name)
                        || blk.path[0].eq_ignore_ascii_case(bare))
                    && (blk.path.len() == 1 || blk.path[1].eq_ignore_ascii_case(&inst.module))
            };
            if hit {
                named_matched.push(i);
                apply_binding(inst, blk);
            }
        }
    }
    for blk in &cfg.blocks {
        if !blk.others {
            continue;
        }
        for (i, inst) in out.iter_mut().enumerate() {
            if named_matched.contains(&i) {
                continue;
            }
            if blk.path.len() >= 2 && !blk.path[1].eq_ignore_ascii_case(&inst.module) {
                continue;
            }
            apply_binding(inst, blk);
        }
    }
    out
}

fn conn_for<'a>(conns: &'a [Conn], ports: &[PortIr], i: usize) -> Option<&'a Expr> {
    // Named connections match by name; positional fill in order.
    let mut positional = 0;
    for c in conns {
        match c {
            Conn::Named(n, e) => {
                if ports.get(i).is_some_and(|p| p.name == *n) {
                    return Some(e);
                }
            }
            Conn::Positional(e) => {
                if positional == i {
                    return Some(e);
                }
                positional += 1;
            }
            // Shorthand/wildcard conns are expanded to Named before the child
            // is instantiated; treat any leftover as unconnected.
            Conn::ByName(_) | Conn::Wildcard => {}
        }
    }
    None
}

fn port_dir_kind(d: Dir) -> SigKind {
    match d {
        Dir::In => SigKind::Input,
        Dir::Out => SigKind::Output,
        Dir::Inout => SigKind::Inout,
    }
}

/// Literal bound of a select/range bound expression, if constant. Field
/// splices lower to literal constants; anything dynamic falls back to the
/// bridge's X default.
fn const_bound(e: &Expr) -> Option<usize> {
    let Expr::Lit(v) = e else { return None };
    usize::try_from(v.to_i64()?).ok()
}
