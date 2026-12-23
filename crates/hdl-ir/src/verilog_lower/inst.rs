//! Module instantiation lowering: header scan (module name, `#(...)`
//! parameter group, instance name), port connections, parameter overrides,
//! and the generate-scope name prefixing. Split out of `verilog_lower.rs`
//! to keep it at its standards baseline.

use std::collections::HashMap;

use super::{is_expr_node, real_children, Conn, Lower};
use crate::ir::{Expr, InstIr, ModuleIr, SigId, SignalIr};
use crate::value::Value;
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::kinds::SyntaxKind;

impl<'a> Lower<'a> {
    pub(super) fn lower_inst(
        &mut self,
        module: &mut ModuleIr,
        inst: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        let kids = real_children(inst);
        let (module_name, mut inst_name, i) = self.inst_header(&kids);
        // Gate primitives (`and g(o,a,b);`, unnamed and multi-instance forms
        // included) lower to continuous assigns, not to a module instance.
        if super::netres::is_gate(&module_name) {
            self.lower_gate_inst(module, inst, &module_name, env);
            return;
        }
        // A user-defined primitive instantiation lowers like a gate (own
        // per-instance terminal lists): to assigns, or a process + assign.
        if self.udps.contains_key(&module_name) {
            self.lower_udp_inst_stmt(module, inst, &module_name, env);
            return;
        }
        // A SystemVerilog interface instance (`count_if bus_i();`): no
        // InstIr — the interface's member signals expand into flat signals
        // named `bus_i.member` in the instantiating module.
        if self.interfaces.contains_key(&module_name) {
            self.lower_iface_instance(module, &module_name, &inst_name);
            return;
        }
        // The child's interface-typed ports, for conn expansion below.
        let child_port_ifaces = self.port_ifaces.get(&module_name).cloned();
        let conns = self.lower_inst_conns(&kids[i..], child_port_ifaces.as_ref(), env);
        let mut param_overrides = Vec::new();
        for c in &kids[1..] {
            if c.kind() == SyntaxKind::ParamAssign {
                param_overrides.push(self.lower_param_assign(c, env));
            }
        }
        if inst_name.is_empty() {
            self.err(inst.span(), "instance without a name");
            return;
        }
        if !self.gen_path.is_empty() {
            inst_name = format!("{}.{}", self.gen_path.join("."), inst_name);
        }
        // The Inst node's span starts at the leading trivia the parser
        // flushed into it; anchor on the first real child (the module name)
        // so the location names the statement itself.
        let at = real_children(inst)
            .first()
            .map(|k| crate::debug::span_loc(k.span(), self.db));
        self.push_instances(
            module,
            &module_name,
            &inst_name,
            &param_overrides,
            &conns,
            kids.get(i).filter(|k| k.kind() == SyntaxKind::Range),
            env,
            at,
        );
    }

    /// The instance's port connections: a `.port(iface_inst)` actual naming
    /// a parent interface instance where the port is interface-typed expands
    /// to one conn per member; everything else lowers normally.
    fn lower_inst_conns(
        &mut self,
        kids: &[SyntaxNode],
        child_port_ifaces: Option<&HashMap<String, String>>,
        env: &HashMap<String, Value>,
    ) -> Vec<Conn> {
        let mut conns = Vec::new();
        for c in kids {
            if c.kind() != SyntaxKind::PortConn {
                continue;
            }
            let iface = child_port_ifaces.and_then(|pf| {
                let name = real_children(c)
                    .iter()
                    .find(|k| k.kind() == SyntaxKind::Name)
                    .map(|k| self.text(k).to_ascii_lowercase());
                name.as_deref().and_then(|n| pf.get(n)).cloned()
            });
            match iface {
                Some(ifc) => conns.extend(self.lower_iface_conn(c.clone(), &ifc)),
                None => conns.push(self.lower_conn(c, env)),
            }
        }
        conns
    }

    /// Push one `InstIr` per instance — an instance range `m g[3:0](a, o);`
    /// unrolls to one instance per bit, each terminal connected to that bit
    /// (like a gate range).
    #[allow(clippy::too_many_arguments)]
    fn push_instances(
        &mut self,
        module: &mut ModuleIr,
        module_name: &str,
        inst_name: &str,
        param_overrides: &[(Option<String>, Expr)],
        conns: &[Conn],
        range: Option<&SyntaxNode>,
        env: &HashMap<String, Value>,
        at: Option<String>,
    ) {
        let bits: Vec<Option<usize>> = match range {
            Some(r) => match self.range_indices(r, env) {
                Some(v) => v.into_iter().map(Some).collect(),
                None => return,
            },
            None => vec![None],
        };
        for b in bits {
            let name = match b {
                Some(bit) => format!("{inst_name}[{bit}]"),
                None => inst_name.to_string(),
            };
            let bconns: Vec<Conn> = conns.iter().map(|c| self.bit_conn(c, b)).collect();
            self.inst_conns.insert(name.clone(), bconns.clone());
            module.instances.push(InstIr {
                module: module_name.to_string(),
                name,
                param_overrides: param_overrides.to_vec(),
                conns: bconns,
                config: None,
                at: at.clone(),
            });
        }
    }

    /// Scan the instance header: module name, the `#(...)` parameter
    /// override group (skipped whole), instance name; returns them with the
    /// number of children consumed.
    fn inst_header(&self, kids: &[SyntaxNode]) -> (String, String, usize) {
        let mut module_name = String::new();
        let mut inst_name = String::new();
        let mut i = 0;
        if kids.first().is_some_and(|k| k.kind() == SyntaxKind::Name) {
            module_name = self.text(&kids[0]);
            i = 1;
        }
        // `#(...)` parameter overrides arrive as ParamAssign nodes inside the
        // parens — skip the whole `#( ... )` group when looking for the name.
        if i < kids.len() && self.text(&kids[i]) == "#" {
            i += 1; // `#`
            let mut depth = 0i32;
            while i < kids.len() {
                let t = self.text(&kids[i]);
                if t == "(" {
                    depth += 1;
                } else if t == ")" {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                }
                i += 1;
            }
        }
        if i < kids.len() && kids[i].kind() == SyntaxKind::Name {
            inst_name = self.text(&kids[i]);
            i += 1;
        }
        (module_name, inst_name, i)
    }

    /// `.name(expr)` or positional — from a ParamAssign node.
    fn lower_param_assign(
        &mut self,
        c: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) -> (Option<String>, Expr) {
        let kids = real_children(c);
        let named = kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ".");
        let name_pos = if named {
            kids.iter().position(|k| k.kind() == SyntaxKind::Name)
        } else {
            None
        };
        let name = name_pos.map(|i| self.text(&kids[i]));
        let expr = kids
            .iter()
            .enumerate()
            .find(|(i, k)| Some(*i) != name_pos && is_expr_node(k.kind()))
            .map(|(_, k)| self.lower_expr(k, env))
            .unwrap_or(Expr::Lit(Value::x(1)));
        (name, expr)
    }

    pub(super) fn lower_conn(&mut self, c: &SyntaxNode, env: &HashMap<String, Value>) -> Conn {
        let kids = real_children(c);
        // `.*` — the wildcard marker is the lone `*` punct child.
        if kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "*")
        {
            return Conn::Wildcard;
        }
        // First Name child = port name; first expr node after it = connection.
        let name_pos = kids.iter().position(|k| k.kind() == SyntaxKind::Name);
        let name = name_pos.map(|i| self.text(&kids[i]));
        let expr = kids
            .iter()
            .enumerate()
            .find(|(i, k)| Some(*i) != name_pos && is_expr_node(k.kind()))
            .map(|(_, k)| self.lower_expr(k, env));
        // A leading `.` distinguishes the shorthand `.name` from a
        // positional connection whose expression is itself a bare name:
        // `u(c_sig)` is positional (port 0 <- c_sig), `.c` is the
        // same-named shorthand (IEEE 1364-2005 12.3.7 / 1800-2017 23.3.2).
        let dot_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ".");
        let shorthand = matches!((dot_pos, name_pos), (Some(dp), Some(np)) if dp < np);
        // An empty actual — `.name ()` — is an explicitly UNCONNECTED port
        // (IEEE 1800-2017 23.3.2.2), not a shorthand: only a paren-less
        // `.name` is (23.3.2.4). The named-open convention (a 1-bit X
        // actual) is what the elaborator filters to the unassociated-port
        // path, like a VHDL `open`.
        let empty_actual = !shorthand
            || kids
                .iter()
                .any(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "(");
        match (name, expr) {
            (Some(n), Some(e)) => Conn::Named(n, e),
            (None, Some(e)) => Conn::Positional(e),
            (Some(n), None) if !empty_actual => Conn::ByName(n),
            (Some(n), None) if shorthand => Conn::Named(n, Expr::Lit(Value::x(1))),
            (Some(_), None) => {
                let name_i = name_pos.expect("matched the Some(name) arm above");
                Conn::Positional(self.lower_expr(&kids[name_i], env))
            }
            (None, None) => Conn::Positional(Expr::Lit(Value::x(1))),
        }
    }
}

impl<'a> Lower<'a> {
    /// Lower every top-level `interface` node into a template
    /// (`self.interfaces`), before any module: interface-typed ports and
    /// interface instances in any module resolve against these. Interface
    /// functions register under `iface::name` like package functions.
    pub(super) fn register_interface_templates(&mut self, children: &[SyntaxNode]) {
        for child in children {
            if child.kind() != SyntaxKind::Interface {
                continue;
            }
            let ir = self.lower_module(child);
            for f in &ir.functions {
                self.funcs_all
                    .entry(format!("{}::{}", ir.name, f.name).to_ascii_lowercase())
                    .or_default()
                    .push(f.clone());
            }
            self.interfaces.insert(ir.name.clone(), ir);
        }
    }

    /// An interface instance `count_if bus_i();` expands the interface's
    /// member signals into flat signals named `bus_i.member` in the
    /// instantiating module (no InstIr). Member mem/real configurations
    /// carry over; the member names register immediately so later items
    /// (`bus_i.req = 1'b1;`) resolve.
    fn lower_iface_instance(&mut self, module: &mut ModuleIr, iface: &str, inst_name: &str) {
        let Some(tpl) = self.interfaces.get(iface).cloned() else {
            self.missing_ifaces.push(iface.to_string());
            return;
        };
        for m in &tpl.signals {
            let name = format!("{}.{}", inst_name, m.name);
            let id = module.signals.len() as SigId;
            module.signals.push(SignalIr {
                name: name.clone(),
                width: m.width,
                kind: m.kind,
                init: m.init.clone(),
                mem: m.mem,
                signed: m.signed,
                origin: crate::ir::SignalOrigin::Normal,
                res_fn: m.res_fn.clone(),
                dims: Vec::new(),
            });
            self.names.insert(name, id);
        }
        self.iface_insts
            .insert(inst_name.to_string(), tpl.name.clone());
    }

    /// `.bus(bus_i)` connected to an interface-typed port of the child:
    /// expands to one Named conn per interface member, `.bus.member` ← the
    /// parent's matching interface-instance signal. The actual must name a
    /// parent interface instance of the same interface type.
    fn lower_iface_conn(&mut self, c: SyntaxNode, iface: &str) -> Vec<Conn> {
        let kids = real_children(&c);
        let name_pos = kids.iter().position(|k| k.kind() == SyntaxKind::Name);
        let port = name_pos.map(|i| self.text(&kids[i])).unwrap_or_default();
        let actual = kids
            .iter()
            .enumerate()
            .find(|(i, k)| Some(*i) != name_pos && k.kind() == SyntaxKind::Name)
            .map(|(_, k)| self.text(k));
        let Some(actual) = actual else {
            self.err(
                c.span(),
                format!("interface port '{port}' needs an interface instance actual"),
            );
            return Vec::new();
        };
        if self.iface_insts.get(&actual).map(String::as_str) != Some(iface) {
            self.err(
                c.span(),
                format!("port '{port}' is an interface '{iface}' but '{actual}' is not one"),
            );
            return Vec::new();
        }
        let Some(tpl) = self.interfaces.get(iface).cloned() else {
            self.missing_ifaces.push(iface.to_string());
            return Vec::new();
        };
        let mut out = Vec::new();
        for m in &tpl.signals {
            let pname = format!("{}.{}", port, m.name);
            let aname = format!("{}.{}", actual, m.name);
            let Some(&id) = self.names.get(&aname) else {
                self.err(
                    c.span(),
                    format!("interface instance '{actual}' has no member '{}'", m.name),
                );
                continue;
            };
            out.push(Conn::Named(pname, Expr::Sig(id)));
        }
        out
    }
}

impl<'a> Lower<'a> {
    /// One connection of a range instance, bit-selected to `bit` when the
    /// instance is per-bit (`ByName` shorthand resolves to its whole signal
    /// first, so it is wrapped too).
    fn bit_conn(&self, c: &Conn, b: Option<usize>) -> Conn {
        let Some(bit) = b else {
            return c.clone();
        };
        match c {
            Conn::Positional(e) => Conn::Positional(bit_expr(e, bit)),
            Conn::Named(n, e) => Conn::Named(n.clone(), bit_expr(e, bit)),
            Conn::ByName(n) => match self.sig_id(n) {
                Some(id) => Conn::Positional(bit_expr(&Expr::Sig(id), bit)),
                None => c.clone(),
            },
            Conn::Wildcard => c.clone(),
        }
    }
}

/// One terminal expr bit-selected to `bit` for a range instance.
fn bit_expr(e: &Expr, bit: usize) -> Expr {
    Expr::Idx {
        e: Box::new(e.clone()),
        i: Box::new(Expr::Lit(Value::from_u64(32, bit as u64))),
    }
}
