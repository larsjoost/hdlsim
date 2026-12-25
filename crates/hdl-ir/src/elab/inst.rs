//! Per-instance flattening: the `Flat::instantiate` recursion, port
//! connection resolution (`.name` shorthand, `.*` wildcards), and VHDL
//! configuration block bindings. Split out of `elab.rs` to keep it at its
//! standards baseline.

use super::funcs::flat_func_from;
use super::inst_bind::{apply_config_blocks, bind_child_params};
use super::inst_conn::{conn_base_name, conn_for, conn_index, const_bound, port_dir_kind};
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
            let id = self.new_sig(
                name,
                s.width,
                s.kind,
                s.init.clone(),
                scope,
                s.signed,
                s.origin,
                s.res_fn.clone(),
                m.is_vhdl,
            );
            self.signals[id as usize].mem = s.mem;
            self.signals[id as usize].dims = s.dims.clone();
            // Array-of-array element index shape for the port bridge (see `Flat::elem_dims`).
            if let Some(ed) = m.elem_dims.get(&s.name) {
                self.elem_dims.insert(id, ed.clone());
            }
            // Enum-indexed array signals: the per-dim literal lists, for
            // the watch element lines (see `Flat::index_enums`).
            if let Some(ie) = m.index_enums.get(&s.name) {
                self.index_enums.insert(id, ie.clone());
            }
            // Real-typed record fields decode as IEEE-754 in the simulator.
            if let Some(r) = m.real_ranges.get(&s.name) {
                self.signals[id as usize].real_ranges = r.clone();
            }
            map.push(id);
        }
        // Process-local variables with runtime-valued array constraints
        // (see `ModuleIr::proc_dyn_locals`): remap the recorded width/init
        // expressions to flat ids, preserving registration order (a later
        // variable's constraint may read an earlier one's `'length`).
        for (name, wexpr, iexpr) in &m.proc_dyn_locals {
            if let Some(i) = m.signals.iter().position(|s| &s.name == name) {
                if let Some(&fid) = map.get(i).filter(|&&f| f != FlatSigId::MAX) {
                    self.proc_dyn_locals.push((
                        fid,
                        remap_expr(wexpr, &map),
                        iexpr.as_ref().map(|e| remap_expr(e, &map)),
                    ));
                }
            }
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
            // Collect all named conns matching this port (element-wise
            // formals like `i_data(0) => a, i_data(1) => b` produce
            // multiple conns with the same base name).
            let matching: Vec<&Conn> = conns
                .iter()
                .filter(|c| match c {
                    Conn::Named(n, _) => {
                        m.ports.get(i).is_some_and(|p| p.name == conn_base_name(n))
                    }
                    _ => false,
                })
                .collect();
            let has_indexed = matching.iter().any(|c| match c {
                Conn::Named(n, _) => conn_index(n).is_some(),
                _ => false,
            });
            if has_indexed {
                self.connect_indexed_port(m, port, &matching, scope, where_, map);
                continue;
            }
            let conn = conn_for(conns, &m.ports, i);
            // An explicit `open` actual (lowered to a 1-bit X literal) is an
            // unassociated port: fall through to the default-init path.
            let conn = conn
                .filter(|e| !matches!(e, Expr::Lit(v) if v.width() == 1 && v.to_u64().is_none()));
            match conn {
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
                        crate::ir::SignalOrigin::Normal,
                        psig.res_fn.clone(),
                        m.is_vhdl,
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

    /// Width estimate of a port actual over the parent's signal table, for
    /// sizing the bridge signal. Only shapes elab can resolve exactly
    /// (literals, mem-word element selects, literal field splices, concats
    /// of those) grow the bridge; anything else returns 0 and leaves the
    /// port's declared width in charge.
    fn bridge_actual_width(&self, e: &Expr) -> usize {
        match e {
            Expr::Lit(v) => v.width(),
            Expr::Real(_) => 64,
            Expr::Idx { e: base, .. } => match &**base {
                // A mem signal's element select reads one word.
                Expr::Sig(s) if self.signals[*s as usize].mem.is_some() => {
                    self.signals[*s as usize].width.max(1)
                }
                _ => 1,
            },
            Expr::Sel { msb, lsb, .. } => match (const_bound(msb), const_bound(lsb)) {
                (Some(hi), Some(lo)) => hi.abs_diff(lo) + 1,
                _ => 1,
            },
            Expr::Concat(parts) => parts
                .iter()
                .map(|p| self.bridge_actual_width(p))
                .fold(0usize, usize::saturating_add),
            Expr::Signed(e) | Expr::Resize { e, .. } => self.bridge_actual_width(e),
            _ => 0,
        }
    }

    /// A port with an actual: alias a plain signal actual (the child port
    /// *is* the parent signal); anything else bridges through an implicit
    /// Connect a port via element-wise indexed formals (`i_data(0) => a,
    /// i_data(1) => b`). Creates a bridge memory signal for the port and
    /// assigns each connected element between the bridge and the actual.
    fn connect_indexed_port(
        &mut self,
        m: &ModuleIr,
        port: &PortIr,
        matching: &[&Conn],
        scope: ScopeId,
        where_: &str,
        map: &mut [FlatSigId],
    ) {
        let psig = &m.signals[port.sig as usize];
        let imp_name = format!("{}.{}", where_, port.name);
        let kind = if psig.kind == SigKind::Real {
            SigKind::Real
        } else {
            port_dir_kind(port.dir)
        };
        // Unconstrained element type (mem row width 1, actual wider):
        // size bridge rows from the widest actual so assigns don't
        // truncate.
        let depth = psig.mem.unwrap_or(1).max(1);
        let row_w = psig.width.max(1) / depth;
        let actual_row_w = matching
            .iter()
            .filter_map(|c| match c {
                Conn::Named(_, Expr::Sig(id)) => Some(self.signals[*id as usize].width),
                _ => None,
            })
            .max()
            .unwrap_or(row_w)
            .max(1);
        let bridge_w = if row_w <= 1 && actual_row_w > 1 {
            actual_row_w * depth
        } else {
            psig.width.max(1)
        };
        let imp = self.new_sig(
            imp_name,
            bridge_w,
            kind,
            psig.init.clone(),
            scope,
            psig.signed,
            crate::ir::SignalOrigin::Normal,
            psig.res_fn.clone(),
            m.is_vhdl,
        );
        self.signals[imp as usize].mem = psig.mem;
        map[port.sig as usize] = imp;
        for c in matching {
            let Conn::Named(n, actual) = c else { continue };
            let Some(idx_str) = conn_index(n) else {
                continue;
            };
            let Ok(idx_val) = idx_str.parse::<u64>() else {
                continue;
            };
            self.connect_indexed_one(imp, port.dir, actual, idx_val);
        }
    }

    /// One indexed connection per port direction: `In` — the actual
    /// drives the element; `Out`/`Inout` — the element drives the actual
    /// (unless the actual is a literal).
    fn connect_indexed_one(&mut self, imp: FlatSigId, dir: Dir, actual: &Expr, idx_val: u64) {
        let elem = Expr::Idx {
            e: Box::new(Expr::Sig(imp)),
            i: Box::new(Expr::Lit(Value::from_u64(32, idx_val))),
        };
        match dir {
            Dir::In => self.assigns.push(FlatAssign {
                lhs: elem,
                rhs: actual.clone(),
                at: None,
            }),
            Dir::Out | Dir::Inout => {
                if !matches!(actual, Expr::Lit(_) | Expr::Real(_)) {
                    self.assigns.push(FlatAssign {
                        lhs: actual.clone(),
                        rhs: elem,
                        at: None,
                    });
                }
            }
        }
    }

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
                let imp = self.bridge_port_signal(m, port, &expr, scope, where_);
                map[port.sig as usize] = imp;
                match port.dir {
                    Dir::In => self.assigns.push(FlatAssign {
                        lhs: Expr::Sig(imp),
                        rhs: expr,
                        at: None,
                    }),
                    Dir::Out | Dir::Inout => {
                        if !matches!(expr, Expr::Lit(_) | Expr::Real(_)) {
                            self.assigns.push(FlatAssign {
                                lhs: expr,
                                rhs: Expr::Sig(imp),
                                at: None,
                            });
                        }
                    }
                }
            }
        }
    }

    /// Create the hidden bridge signal that stands in for a connected
    /// (non-alias) port, sized and typed from the port and its actual.
    fn bridge_port_signal(
        &mut self,
        m: &ModuleIr,
        port: &PortIr,
        expr: &Expr,
        scope: ScopeId,
        where_: &str,
    ) -> FlatSigId {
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
        // An unconstrained port's declared width is a placeholder
        // (1 bit); the actual's shape is the real contract. Size
        // the bridge from the widest of the two so the direction
        // assigns don't truncate (e.g. an out port bound to a
        // mem-word element actual: a 1-bit bridge would drop every
        // bit past the first — same principle as
        // `connect_indexed_port`'s widest-actual row sizing).
        let aw = self.bridge_actual_width(expr);
        // A mem-backed port's `width` is the per-word width, not the
        // object's total (matrix_t(0 to 4, 0 to 7) of std_ulogic
        // registers w=1, mem=40). Spreading the actual's total width
        // across the port's words keeps one mem word per element: a
        // 40x1-bit port bridged by a 40-bit matrix actual must stay 40
        // words of 1 bit — sizing the bridge at 40 bits per word makes
        // `mem_flat` build a 1600-bit image and every function reading
        // the port sees garbage rows.
        let bw = match psig.mem {
            Some(words) if words > 1 => psig.width.max(aw / words).max(1),
            _ => psig.width.max(aw).max(1),
        };
        // A simple (unconverted) association mirrors the actual in
        // both directions, so the bridge must START at the actual's
        // default value, not the port type's X default. A slice
        // actual (`q => rec.phase`) otherwise lends the bridge's X
        // init to the record field at the first settle wave,
        // clobbering the field's LRM default init before the
        // child's driver settles (designs assert on that transient).
        let init = self.slice_actual_init(expr, bw);
        let imp_name = format!("{}.{}", where_, port.name);
        let imp = self.new_sig(
            imp_name.clone(),
            bw,
            kind,
            init,
            scope,
            psig.signed,
            crate::ir::SignalOrigin::Normal,
            psig.res_fn.clone(),
            m.is_vhdl,
        );
        // The bridge stands in for the port's whole object: a 2-D
        // port bridged by an element-select actual would otherwise
        // flatten to 1 element. Copy mem + dims as the open-port
        // path does.
        self.signals[imp as usize].mem = psig.mem;
        self.signals[imp as usize].dims = psig.dims.clone();
        // A mem-word element actual (`mv(j) => a`, `a` an
        // unconstrained array-of-array port): the port's declared
        // dims are a placeholder (empty); the element's own index
        // shape is the real contract — the child's runtime
        // dim-shape reads (`SigAttr` `dimK_*`) answer from the
        // bridge, and without it every dim read folds to 0.
        if psig.dims.is_empty() {
            if let Expr::Idx { e, .. } = expr {
                if let Expr::Sig(s) = &**e {
                    if let Some(ed) = self.elem_dims.get(s) {
                        self.signals[imp as usize].dims = ed.clone();
                    }
                }
            }
        }
        // Record-typed port bridged by an expression: keep
        // the real-field layout for field selects.
        if let Some(r) = m.real_ranges.get(&m.signals[port.sig as usize].name) {
            self.signals[imp as usize].real_ranges = r.clone();
        }
        imp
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
                at: a.at.clone(),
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
            self.functions.push(flat_func_from(f, slots, body));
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
                        required_at: super::error::required_at_suffix(inst.at.as_deref()),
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
}
