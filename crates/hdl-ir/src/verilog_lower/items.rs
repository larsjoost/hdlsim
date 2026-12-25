//! Module-item lowering: the per-item dispatch (`lower_module_item`), SVA
//! `assert property` processes, late Decl/ParamDecl handling inside
//! generate blocks, continuous `assign`, generate-block item recursion,
//! declaration init application, and `parameter` declarations. Split out
//! of `verilog_lower.rs` to keep it at its standards baseline.

use std::collections::HashMap;

use super::{const_eval, is_expr_node, is_module_item, real_children, Lower, TypeDef, TypeKind};
use crate::ir::{
    AssignIr, Edge, Expr, ModuleIr, ParamIr, ProcKind, ProcessIr, Sens, SigId, SigKind, SignalIr,
    Stmt,
};
use crate::value::Value;
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::diagnostic::Diagnostic;
use hdl_syntax::kinds::SyntaxKind;

impl<'a> Lower<'a> {
    pub(super) fn lower_module_item(
        &mut self,
        module: &mut ModuleIr,
        item: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        match item.kind() {
            SyntaxKind::AssertProperty => self.lower_assert_property(module, item, env),
            SyntaxKind::AssumeProperty | SyntaxKind::CoverProperty => {
                self.warn_unsimulated_property(item);
            }
            SyntaxKind::Port | SyntaxKind::Decl | SyntaxKind::ParamDecl => {
                self.lower_late_decl(module, item, env);
            }
            // Handled in the pre-pass.
            SyntaxKind::Typedef | SyntaxKind::Import => {}
            SyntaxKind::Class | SyntaxKind::Package => {}
            SyntaxKind::Assign => self.lower_cont_assign(module, item, env),
            SyntaxKind::Always | SyntaxKind::Initial => self.lower_process(module, item, env),
            SyntaxKind::Function => self.lower_function(module, item, env),
            SyntaxKind::Generate => self.lower_generate(module, item, env),
            SyntaxKind::GenFor => self.lower_gen_for(module, item, env),
            SyntaxKind::GenIf => self.lower_gen_if(module, item, env),
            SyntaxKind::Inst => self.lower_inst(module, item, env),
            _ => self.err(
                item.span(),
                format!("unsupported module item {:?}", item.kind()),
            ),
        }
    }

    /// SVA-lite: parsed, reported, not simulated.
    fn warn_unsimulated_property(&mut self, item: &SyntaxNode) {
        // SVA-lite: parsed, reported, not simulated.
        let what = if item.kind() == SyntaxKind::AssumeProperty {
            "assume"
        } else {
            "cover"
        };
        self.diags.push(Diagnostic::warning(
            "W0401",
            Some(item.span()),
            format!("{} property is parsed but not simulated", what),
        ));
    }

    /// Port/Decl/ParamDecl items reaching the item loop: handled in the
    /// pre-pass / param pass at module level; re-lowering a Decl for its
    /// init value. A ParamDecl inside a generate block was not covered by
    /// the pre-pass, so lower it now.
    fn lower_late_decl(
        &mut self,
        module: &mut ModuleIr,
        item: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        // Handled in the pre-pass / param pass at module level;
        // re-lowering a Decl for its init value. A ParamDecl inside a
        // generate block was not covered by the pre-pass, so lower it now.
        if item.kind() == SyntaxKind::Decl {
            // Declarations inside generate blocks were not registered
            // by the module-level pre-pass: register them now. An inline
            // `enum` type's labels are constants of the enclosing scope
            // (IEEE 1800-2017 6.19) — module_typedef_pass registers them
            // for module-level items; do the same here, before the init
            // values lower (they may reference the labels).
            let dk = real_children(item);
            if dk.iter().any(|k| k.kind() == SyntaxKind::EnumType) {
                self.lower_typedef(item, env, None);
            }
            let width = self.decl_width(&dk, env);
            let tname = self.decl_type_name(&dk);
            for k in &dk {
                if k.kind() == SyntaxKind::Name {
                    let n = self.text(k);
                    if self.sig_id(&n).is_none() {
                        let id = module.signals.len() as SigId;
                        module.signals.push(SignalIr {
                            name: n.clone(),
                            width: width.max(1),
                            kind: SigKind::Wire,
                            init: None,
                            mem: None,
                            signed: false,
                            origin: crate::ir::SignalOrigin::Normal,
                            res_fn: None,
                            dims: Vec::new(),
                        });
                        if let Some(t) = &tname {
                            self.sig_types.insert(id, t.clone());
                        }
                        self.names.insert(n, id);
                    }
                }
            }
            self.lower_decl_init(module, item, env);
        } else if item.kind() == SyntaxKind::ParamDecl {
            self.lower_param(module, item, env);
        }
    }

    /// Continuous `assign lhs = rhs;` at module level.
    fn lower_cont_assign(
        &mut self,
        module: &mut ModuleIr,
        item: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        let kids = real_children(item);
        let eq = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=");
        if let Some(eq) = eq {
            let lhs = kids[..eq].iter().find(|k| is_expr_node(k.kind()));
            let rhs = kids[eq + 1..].iter().find(|k| is_expr_node(k.kind()));
            let delay = kids
                .iter()
                .find(|k| k.kind() == SyntaxKind::Delay)
                .map(|d| self.delay_fs(d, env))
                .unwrap_or(0);
            match (lhs, rhs) {
                (Some(l), Some(r)) => {
                    let lhs = self.lower_expr(l, env);
                    let rhs = self.lower_expr(r, env);
                    let at = Some(crate::debug::span_loc(item.span(), self.db));
                    self.push_cont_assign(module, lhs, rhs, delay, at);
                }
                _ => self.err(item.span(), "malformed assign"),
            }
        } else {
            self.err(item.span(), "assign without `=`");
        }
    }

    /// Const-eval a `#delay` node to femtoseconds (timescale applied); the
    /// first value of a `(rise, fall, ...)` list is the rise delay.
    pub(super) fn delay_fs(&mut self, d: &SyntaxNode, env: &HashMap<String, Value>) -> u64 {
        real_children(d)
            .iter()
            .find(|k| is_expr_node(k.kind()))
            .map(|v| self.lower_expr(v, env))
            .and_then(|e| const_eval(&e, env))
            .and_then(|v| v.to_u64())
            .map(|t| t * self.time_unit_fs)
            .unwrap_or(0)
    }

    /// Push one continuous assign. A positive delay (explicit `#d` plus any
    /// net delay declared on the target, `wire #5 w;`) desugars to an
    /// `always @* #d lhs = rhs` process — the kernel's continuous-assign path
    /// is zero-delay. Transport-delay approximation, not inertial.
    pub(super) fn push_cont_assign(
        &mut self,
        module: &mut ModuleIr,
        lhs: Expr,
        rhs: Expr,
        delay_fs: u64,
        at: Option<String>,
    ) {
        let net_delay = match &lhs {
            Expr::Sig(id) => self.netres.delays.get(id).copied().unwrap_or(0),
            _ => 0,
        };
        let total = delay_fs + net_delay;
        if total == 0 {
            module.assigns.push(AssignIr { lhs, rhs, at });
            return;
        }
        let body = Stmt::Delay {
            time_fs: total,
            stmt: Box::new(Stmt::Assign {
                lhs,
                rhs: rhs.clone(),
                nba: false,
            }),
        };
        // Sensitivity is the RHS read set only (not the LHS, or the process
        // would re-wake on its own delayed output). `initial` fires once at
        // t=0 only for a constant RHS (no wake edges, so no re-trigger);
        // with signal reads the t=0 start is left to the wake on the first
        // RHS change — a t=0 start plus a t=0 RHS change would resume the
        // suspended process instead of restarting it.
        let mut sigs = Vec::new();
        rhs.collect_sigs(&mut sigs);
        sigs.sort_unstable();
        sigs.dedup();
        let initial = sigs.is_empty();
        let sens = Sens::List(
            sigs.into_iter()
                .map(|sig| crate::ir::Edge {
                    sig,
                    kind: crate::ir::EdgeKind::Any,
                    iff: None,
                })
                .collect(),
        );
        module.processes.push(ProcessIr {
            kind: ProcKind::Always,
            sens,
            body,
            label: String::new(),
            origin: "delayed assign".to_string(),
            gen_scope: self.gen_path.join("."),
            initial,
        });
    }

    /// A `generate` block: recurse into its for/if constructs and items.
    fn lower_generate(
        &mut self,
        module: &mut ModuleIr,
        item: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        for k in real_children(item) {
            match k.kind() {
                SyntaxKind::GenFor => self.lower_gen_for(module, &k, env),
                SyntaxKind::GenIf => self.lower_gen_if(module, &k, env),
                SyntaxKind::GenBlock => {
                    for k2 in real_children(&k) {
                        if is_module_item(k2.kind()) {
                            self.lower_module_item(module, &k2, env);
                        }
                    }
                }
                _ if is_module_item(k.kind()) => self.lower_module_item(module, &k, env),
                _ => {}
            }
        }
    }

    /// `assert property (@(sens) ante |-> cons);` lowers to an always process:
    /// `|->` checks `cons` at the same edge, `|=>` waits one more edge; a plain
    /// property checks its expr at every edge. The check itself is the
    /// `$assert` system task (kernel turns a false condition into TestFailed).
    fn lower_assert_property(
        &mut self,
        module: &mut ModuleIr,
        item: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        let kids = real_children(item);
        let sens_node = kids.iter().find(|k| k.kind() == SyntaxKind::SensList);
        let prop_node = kids.iter().find(|k| k.kind() == SyntaxKind::Property);
        let (Some(sens_node), Some(prop_node)) = (sens_node, prop_node) else {
            self.err(item.span(), "malformed assert property");
            return;
        };
        let sens = self.lower_sens_list(sens_node, env);
        let Some(edges) = self.assert_clock_edges(&sens, prop_node) else {
            return;
        };
        let Some(body) = self.assert_body(prop_node, env, edges) else {
            return;
        };
        module.processes.push(ProcessIr {
            kind: ProcKind::Always,
            sens,
            body,
            label: String::new(),
            origin: format!("assert property {}", self.text(prop_node)),
            gen_scope: self.gen_path.join("."),
            initial: false,
        });
    }

    /// The `@(...) `clocking event as an edge list; `None` (with a
    /// diagnostic) for `@*`, which has no meaning for a property.
    fn assert_clock_edges(&mut self, sens: &Sens, prop_node: &SyntaxNode) -> Option<Vec<Edge>> {
        let edges = match sens {
            Sens::List(es) => es.clone(),
            Sens::All => {
                self.err(
                    prop_node.span(),
                    "assert property needs an explicit `@(...)` clocking event",
                );
                return None;
            }
        };
        Some(edges)
    }

    /// The property body: one expr checked at every edge, or `ante |-> cons`
    /// (same edge) / `ante |=> cons` (next edge) for two.
    fn assert_body(
        &mut self,
        prop_node: &SyntaxNode,
        env: &HashMap<String, Value>,
        edges: Vec<Edge>,
    ) -> Option<Stmt> {
        let pk = real_children(prop_node);
        let exprs: Vec<&SyntaxNode> = pk.iter().filter(|k| is_expr_node(k.kind())).collect();
        let op: String = pk
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Punct)
            .map(|k| self.text(k))
            .collect();
        // NB: syscall names are stored without the leading `$`. `sva_assert`
        // (not `assert`, which is VHDL's severity-gated form) always fails on
        // a false condition, per SVA.
        let check = |cons: Expr| Stmt::SysCall {
            name: "sva_assert".to_string(),
            args: vec![cons],
            shapes: Vec::new(),
        };
        // A property nested in parens is the whole body — `(... |-> ...)`
        // with no outer operator: recurse into the inner property.
        if exprs.len() == 1 && exprs[0].kind() == SyntaxKind::ParenExpr {
            let inner = real_children(exprs[0]);
            if let Some(p) = inner.iter().find(|k| k.kind() == SyntaxKind::Property) {
                return self.assert_body(p, env, edges);
            }
        }
        let body = match exprs.len() {
            1 => check(self.lower_expr(exprs[0], env)),
            2 => {
                let ante = self.lower_expr(exprs[0], env);
                let cons = self.lower_expr(exprs[1], env);
                if op.contains('-') {
                    // `|->`: overlapping — consequent holds at the same edge.
                    Stmt::If {
                        cond: ante,
                        then: Box::new(check(cons)),
                        els: None,
                    }
                } else {
                    // `|=>`: consequent holds at the next edge.
                    Stmt::If {
                        cond: ante,
                        then: Box::new(Stmt::Block(vec![Stmt::Wait {
                            sens: edges,
                            body: Box::new(check(cons)),
                        }])),
                        els: None,
                    }
                }
            }
            // `ante |-> ##N cons` (or `ante |=> ##N cons`): the cycle delay
            // between the operators and the consequent is a literal count of
            // clock edges — `##0` checks at the antecedent edge, `##1` at the
            // next (IEEE 1800-2017 16.7). The delay literal is not a property
            // operand; the consequent is checked after N clock waits.
            3 if self.is_cycle_delay(prop_node, exprs[1]) => {
                self.delayed_check_body(&exprs, env, edges)
            }
            _ => {
                self.err(prop_node.span(), "malformed property expression");
                return None;
            }
        };
        Some(body)
    }

    /// Is `mid` the cycle-delay count of an `##N` between the property
    /// operators and the consequent — a literal following the `##` puncts?
    /// The `##N` cycle-delay form: `ante |-> ##N cons` lowers to `if ante`,
    /// then N clock waits, then the consequent check (`##0` = the antecedent
    /// edge, matching `|->`). See [`Self::assert_body`].
    fn delayed_check_body(
        &mut self,
        exprs: &[&SyntaxNode],
        env: &HashMap<String, Value>,
        edges: Vec<Edge>,
    ) -> Stmt {
        let ante = self.lower_expr(exprs[0], env);
        let cons = self.lower_expr(exprs[2], env);
        let n = crate::verilog_lower::const_eval::const_eval(&self.lower_expr(exprs[1], env), env)
            .and_then(|v| v.to_u64())
            .unwrap_or(1);
        let mut body = Stmt::SysCall {
            name: "sva_assert".to_string(),
            args: vec![cons],
            shapes: Vec::new(),
        };
        for _ in 0..n {
            body = Stmt::Wait {
                sens: edges.clone(),
                body: Box::new(body),
            };
        }
        Stmt::If {
            cond: ante,
            then: Box::new(if n == 0 {
                body
            } else {
                Stmt::Block(vec![body])
            }),
            els: None,
        }
    }

    fn is_cycle_delay(&self, prop_node: &SyntaxNode, mid: &SyntaxNode) -> bool {
        if mid.kind() != SyntaxKind::Literal {
            return false;
        }
        let pk = real_children(prop_node);
        let Some(mid_pos) = pk.iter().position(|k| k.span() == mid.span()) else {
            return false;
        };
        // `##` immediately before the count, and the implication op before it.
        mid_pos >= 3 && self.text(&pk[mid_pos - 1]) == "#" && self.text(&pk[mid_pos - 2]) == "#"
    }

    pub(super) fn lower_param(
        &mut self,
        module: &mut ModuleIr,
        p: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        let kids = real_children(p);
        // `parameter type T = ...` declares a type, not a value constant.
        let is_type_param = kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.text(k) == "type");
        let is_localparam = kids
            .first()
            .is_some_and(|k| k.kind() == SyntaxKind::Ident && self.text(k) == "localparam");
        // The `parameter`/`localparam` keyword is optional in a header
        // parameter list (IEEE 1800-2017 A.2.1.1: `#( NAME = default , ... )`
        // is legal for modules and interfaces) — the busdef vendor
        // interfaces use the bare form. Only skip a leading keyword.
        let first = if kids.first().is_some_and(|k| k.kind() == SyntaxKind::Ident) {
            1
        } else {
            0
        };
        let mut i = first;
        while i < kids.len() {
            if kids[i].kind() == SyntaxKind::Name
                && kids.get(i + 1).is_some_and(|k| self.text(k) == "=")
            {
                if is_type_param {
                    self.param_type_def(&kids, i, env);
                    i += 3;
                    continue;
                }
                if let Some(e) = kids.get(i + 2) {
                    if is_expr_node(e.kind()) {
                        self.param_value(module, &kids[i], e, env, !is_localparam);
                        i += 3;
                        continue;
                    }
                }
            }
            i += 1;
        }
    }

    /// `parameter type T = struct/enum/width`: register the type so the
    /// name can be used as a value (type-param passing) and for struct
    /// field selects.
    fn param_type_def(&mut self, kids: &[SyntaxNode], i: usize, env: &HashMap<String, Value>) {
        // `parameter type rule_t = struct packed {...}` or
        // `parameter type t = logic [7:0]`: register the type so the
        // name can be used as a value (type-param passing) and for
        // struct field selects.
        let pname = self.text(&kids[i]);
        match kids.get(i + 2).map(|k| k.kind()) {
            Some(SyntaxKind::StructType) => {
                let td = self.struct_type_def(&kids[i + 2], env);
                self.types.insert(pname, td);
            }
            Some(SyntaxKind::EnumType) => {
                self.types.insert(
                    pname,
                    TypeDef {
                        width: 32,
                        signed: false,
                        real: false,
                        kind: TypeKind::Plain,
                    },
                );
            }
            _ => {
                let mut width = 1usize;
                if kids
                    .get(i + 3)
                    .is_some_and(|k| k.kind() == SyntaxKind::Range)
                {
                    width = self.range_width(&kids[i + 3], env);
                }
                self.types.insert(
                    pname,
                    TypeDef {
                        width,
                        signed: false,
                        real: false,
                        kind: TypeKind::Plain,
                    },
                );
            }
        }
    }

    fn variant_param_override(&self, module: &ModuleIr, name: &str) -> Option<Value> {
        let variant = self.variant.as_ref()?;
        if module.name != format!("{}{}", variant.target, variant.suffix) {
            return None;
        }
        variant.overrides.get(name).cloned()
    }

    /// One `name = expr` parameter value: push it (unless the module-level
    /// pass already did) and expose it as a constant to later items.
    fn param_value(
        &mut self,
        module: &mut ModuleIr,
        name_node: &SyntaxNode,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        allow_override: bool,
    ) {
        let expr = self.lower_expr(e, env);
        let default = self.ce(&expr, env).unwrap_or_else(|| Value::x(32));
        let pname = self.text(name_node);
        let val = if allow_override {
            self.variant_param_override(module, &pname)
                .unwrap_or(default)
        } else {
            default
        };
        // The module-level param pass may have registered this
        // already (lower_module_item re-lowers ParamDecls inside
        // generate blocks) — don't push a duplicate.
        if !module.params.iter().any(|p| p.name == pname) {
            module.params.push(ParamIr {
                name: pname.clone(),
                default: val.clone(),
                ty: None,
            });
        }
        // Also visible as a constant to later items (e.g. decls
        // inside generate blocks that the pre-pass did not see).
        self.gconsts.insert(pname, val);
    }
}
