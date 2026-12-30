//! Verilog function/task lowering to [`FuncIr`]: header scan (name, return
//! width, formals, locals, body), the slot-space body swap (slot 0 = return
//! value, then args, then locals), and the module hook. Split out of
//! `verilog_lower.rs` to keep it at its standards baseline.

use std::collections::HashMap;

use super::{is_expr_node, is_stmt_node, real_children, type_kw_width, Lower};
use crate::ir::{ArgMode, FormalClass, FuncIr, SigId, SigKind, SignalIr, Stmt};
use crate::value::Value;
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::kinds::SyntaxKind;

use crate::ir::ModuleIr;

impl<'a> Lower<'a> {
    pub(super) fn lower_function(
        &mut self,
        module: &mut ModuleIr,
        f: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        let func = self.lower_function_ir(f, env);
        module.functions.push(func);
    }

    pub(super) fn lower_function_ir(
        &mut self,
        f: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) -> FuncIr {
        let kids = real_children(f);
        let header_end = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Name)
            .unwrap_or(kids.len());
        let ret_ty = if self.nodes_real(&kids[..header_end]) {
            "real".to_string()
        } else {
            String::new()
        };
        let (name, ret_width, arg_nodes, param_nodes, local_nodes, body_nodes) =
            self.split_function_items(&kids, env);
        // Slot 0 is the function name (the return value); args follow.
        let mut slots: Vec<(String, usize)> = vec![(name.clone(), ret_width.max(1))];
        let args = self.func_args(&arg_nodes, env, &mut slots);
        // Local params extend the constant env for the locals' ranges and
        // the body. Like generate-block params (see `param_value`), the name
        // registers unqualified in gconsts — a module-level constant, not a
        // ModuleIr param, so outside parameter overrides cannot touch it.
        let fn_env = self.fn_local_params(&param_nodes, env);
        let mut locals = self.func_locals(&local_nodes, &fn_env, &mut slots);
        let (body, extra_locals) = self.func_body_slots(&slots, &body_nodes, &fn_env);
        locals.extend(extra_locals);
        FuncIr {
            name,
            ret_width,
            ret_ty,
            // Verilog task formals record no directions today — all `in`.
            modes: vec![ArgMode::In; args.len()],
            classes: vec![FormalClass::Constant; args.len()],
            args,
            formal_enums: Vec::new(),
            arg_real_ranges: Vec::new(),
            local_real_ranges: Vec::new(),
            defaults: Vec::new(),
            locals,
            dyn_locals: Vec::new(),
            uplevel: Vec::new(),
            body,
            hidden: Vec::new(),
        }
    }

    fn nodes_real(&self, nodes: &[SyntaxNode]) -> bool {
        nodes
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.text(k) == "real")
    }

    /// Formal widths: `args` as `(name, width, mode)` triples (Verilog
    /// task formals record no directions — all `in`), pushed in parallel
    /// into the caller-seeded `slots` table.
    /// Classify a function's items: name, return width, ports, body
    /// `localparam`s, local declarations, body statements.
    fn split_function_items(
        &mut self,
        kids: &[SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> (
        String,
        usize,
        Vec<SyntaxNode>,
        Vec<SyntaxNode>,
        Vec<SyntaxNode>,
        Vec<SyntaxNode>,
    ) {
        let mut name = String::new();
        let mut ret_width = 1usize;
        let mut arg_nodes = Vec::new();
        let mut param_nodes = Vec::new();
        let mut local_nodes = Vec::new();
        let mut body_nodes = Vec::new();
        for k in kids {
            match k.kind() {
                SyntaxKind::Name if name.is_empty() => name = self.text(k),
                SyntaxKind::Range => ret_width = self.range_width(k, env),
                // Return type keyword (`function int f...`): pick up its width.
                SyntaxKind::Ident if name.is_empty() => {
                    if let Some(w) = type_kw_width(&self.text(k)) {
                        ret_width = w;
                    }
                }
                SyntaxKind::Port => arg_nodes.push(k.clone()),
                SyntaxKind::ParamDecl => param_nodes.push(k.clone()),
                SyntaxKind::Decl => local_nodes.push(k.clone()),
                _ if is_stmt_node(k.kind()) => body_nodes.push(k.clone()),
                _ => {}
            }
        }
        (
            name,
            ret_width,
            arg_nodes,
            param_nodes,
            local_nodes,
            body_nodes,
        )
    }

    /// Register a function body's `localparam`s (`localparam integer n = 16;`
    /// — vendor XPM hstr2bin/str2bin) in the constant env AND gconsts: they
    /// must be in scope for the FOLLOWING locals' ranges and the body's loop
    /// bounds. Unqualified, like generate-block params (see `param_value`) —
    /// a module-level constant, not a ModuleIr param, so outside parameter
    /// overrides cannot touch it.
    fn fn_local_params(
        &mut self,
        param_nodes: &[SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> HashMap<String, Value> {
        let mut fn_env = env.clone();
        for p in param_nodes {
            let pk = real_children(p);
            let mut i = if pk.first().is_some_and(|k| k.kind() == SyntaxKind::Ident) {
                1
            } else {
                0
            };
            while i < pk.len() {
                if pk[i].kind() == SyntaxKind::Name
                    && pk.get(i + 1).is_some_and(|k| self.text(k) == "=")
                {
                    if let Some(e) = pk.get(i + 2) {
                        if is_expr_node(e.kind()) {
                            let expr = self.lower_expr(e, &fn_env);
                            let val = self.ce(&expr, &fn_env).unwrap_or_else(|| Value::x(32));
                            fn_env.insert(self.text(&pk[i]), val.clone());
                            self.gconsts.insert(self.text(&pk[i]), val);
                        }
                    }
                    i += 3;
                    continue;
                }
                i += 1;
            }
        }
        fn_env
    }

    fn func_args(
        &mut self,
        arg_nodes: &[SyntaxNode],
        env: &HashMap<String, Value>,
        slots: &mut Vec<(String, usize)>,
    ) -> Vec<(String, usize, String)> {
        let mut args = Vec::new();
        for a in arg_nodes {
            let ak = real_children(a);
            let aname = ak
                .iter()
                .find(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k))
                .unwrap_or_default();
            let aw = ak
                .iter()
                .find(|k| k.kind() == SyntaxKind::Range)
                .map(|r| self.range_width(r, env))
                .or_else(|| {
                    ak.iter()
                        .filter(|k| k.kind() == SyntaxKind::Ident)
                        .find_map(|k| type_kw_width(&self.text(k)))
                })
                .unwrap_or(1);
            let aty = if self.nodes_real(&ak) { "real" } else { "" };
            args.push((aname.clone(), aw, aty.to_string()));
            slots.push((aname, aw));
        }
        args
    }

    /// Locals: one `SignalIr` per declared name, registered in `slots` too.
    fn func_locals(
        &mut self,
        local_nodes: &[SyntaxNode],
        env: &HashMap<String, Value>,
        slots: &mut Vec<(String, usize)>,
    ) -> Vec<SignalIr> {
        let mut locals = Vec::new();
        for d in local_nodes {
            let dk = real_children(d);
            let width = dk
                .iter()
                .find(|k| k.kind() == SyntaxKind::Range)
                .map(|r| self.range_width(r, env))
                .or_else(|| {
                    dk.iter()
                        .filter(|k| k.kind() == SyntaxKind::Ident)
                        .find_map(|k| type_kw_width(&self.text(k)))
                })
                .unwrap_or(1);
            let kind = if self.nodes_real(&dk) {
                SigKind::Real
            } else {
                SigKind::Reg
            };
            for k in &dk {
                if k.kind() == SyntaxKind::Name {
                    let n = self.text(k);
                    locals.push(SignalIr {
                        name: n.clone(),
                        width,
                        kind,
                        init: None,
                        mem: None,
                        signed: false,
                        origin: crate::ir::SignalOrigin::Normal,
                        res_fn: None,
                        dims: Vec::new(),
                    });
                    slots.push((n, width));
                }
            }
        }
        locals
    }

    /// Lower the body in slot space: names map to slot indexes while the
    /// body lowers, then the previous scope is restored.
    fn func_body_slots(
        &mut self,
        slots: &[(String, usize)],
        body_nodes: &[SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> (Stmt, Vec<SignalIr>) {
        let saved_names = std::mem::take(&mut self.names);
        self.names = slots
            .iter()
            .enumerate()
            .map(|(i, (n, _))| (n.clone(), i as SigId))
            .collect();
        let saved_in_fn = self.in_function;
        let saved_next_slot = self.fn_next_slot;
        let saved_extra_locals = std::mem::take(&mut self.fn_extra_locals);
        self.in_function = true;
        self.fn_next_slot = slots.len();
        self.local_scopes.push(HashMap::new());
        let body = Stmt::Block(body_nodes.iter().map(|s| self.lower_stmt(s, env)).collect());
        self.local_scopes.pop();
        let extra_locals = std::mem::take(&mut self.fn_extra_locals);
        self.fn_extra_locals = saved_extra_locals;
        self.fn_next_slot = saved_next_slot;
        self.in_function = saved_in_fn;
        self.names = saved_names;
        (body, extra_locals)
    }
}
