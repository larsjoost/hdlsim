//! Module instantiation lowering: header scan (module name, `#(...)`
//! parameter group, instance name), port connections, parameter overrides,
//! and the generate-scope name prefixing. Split out of `verilog_lower.rs`
//! to keep it at its standards baseline.

use std::collections::HashMap;

use super::{is_expr_node, real_children, Conn, Lower};
use crate::ir::{Expr, InstIr, ModuleIr};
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
        let mut conns = Vec::new();
        for c in &kids[i..] {
            if c.kind() == SyntaxKind::PortConn {
                conns.push(self.lower_conn(c, env))
            }
        }
        let mut param_overrides = Vec::new();
        for c in &kids[1..] {
            if c.kind() == SyntaxKind::ParamAssign {
                let (n, e) = self.lower_param_assign(c, env);
                param_overrides.push((Some(n), e));
            }
        }
        if inst_name.is_empty() {
            self.err(inst.span(), "instance without a name");
            return;
        }
        if !self.gen_path.is_empty() {
            inst_name = format!("{}.{}", self.gen_path.join("."), inst_name);
        }
        self.push_instances(
            module,
            &module_name,
            &inst_name,
            &param_overrides,
            &conns,
            kids.get(i).filter(|k| k.kind() == SyntaxKind::Range),
            env,
        );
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
    ) -> (String, Expr) {
        let kids = real_children(c);
        // The first Name child is the port/parameter name; the expression is
        // the first expr node *after* it (a Name can be both).
        let name_pos = kids.iter().position(|k| k.kind() == SyntaxKind::Name);
        let name = name_pos.map(|i| self.text(&kids[i])).unwrap_or_default();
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
        match (name, expr) {
            (Some(n), Some(e)) => Conn::Named(n, e),
            (None, Some(e)) => Conn::Positional(e),
            // `.name` shorthand: bind to the same-named signal in scope.
            (Some(n), None) => Conn::ByName(n),
            (None, None) => Conn::Positional(Expr::Lit(Value::x(1))),
        }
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
