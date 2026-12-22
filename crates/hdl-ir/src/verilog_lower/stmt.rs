//! Statement lowering: the spanned-statement wrapper, the per-kind
//! dispatcher, and the non-loop, non-assignment statement forms (SVA
//! asserts, blocks, if, case, block-level declarations, return, delay,
//! wait, syscalls). Loop desugaring lives in `stmt_loop.rs`, assignments
//! in `stmt_assign.rs`; split out of `verilog_lower.rs` to keep it at its
//! standards baseline.

use hdl_syntax::expect_invariant;
use std::collections::HashMap;

use super::const_eval::const_eval;
use super::{is_expr_node, is_stmt_node, real_children, type_kw_signed, type_kw_width, Lower};
use crate::ir::{Expr, Sens, SigKind, SignalIr, Stmt};
use crate::value::{UnOp, Value, VDASH, VX, VZ};
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::diagnostic::Diagnostic;
use hdl_syntax::kinds::SyntaxKind;

impl<'a> Lower<'a> {
    /// Lower one statement, wrapped in a `Stmt::Spanned` with its source span
    /// (drives line/branch coverage). Recursive calls go through this wrapper,
    /// so every nested statement is spanned too.
    /// For-loop init statement. `for (int i = 0; ...)` arrives as a
    /// StmtAssign whose leading type keyword marks it as a declaration:
    /// register the loop variable, then emit its initializer assignment.
    pub(super) fn lower_for_init(&mut self, st: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        if st.kind() == SyntaxKind::StmtAssign {
            let ik = real_children(st);
            let name_pos = ik.iter().position(|k| k.kind() == SyntaxKind::Name);
            let is_decl = name_pos.is_some_and(|np| {
                ik[..np].iter().any(|k| {
                    k.kind() == SyntaxKind::Ident && type_kw_width(&self.text(k)).is_some()
                })
            });
            if is_decl {
                let np =
                    expect_invariant!(name_pos, "is_decl is only true when name_pos was found");
                let n = self.text(&ik[np]);
                // The declared type keyword carries width and signedness:
                // `int j` is signed (IEEE 1800-2017 4.2.2), so a downward
                // `for (int j = 1; j >= 0; j = j - 1)` terminates at -1
                // instead of wrapping 0-1 → 2^32-1.
                let (width, signed) = ik[..np]
                    .iter()
                    .find(|k| k.kind() == SyntaxKind::Ident)
                    .map(|k| {
                        let t = self.text(k);
                        (type_kw_width(&t).unwrap_or(32), type_kw_signed(&t))
                    })
                    .unwrap_or((32, false));
                let id = self.alloc_statement_signal(
                    SignalIr {
                        name: n.clone(),
                        width,
                        kind: SigKind::Wire,
                        init: None,
                        mem: None,
                        signed,
                        origin: crate::ir::SignalOrigin::Normal,
                        res_fn: None,
                        dims: Vec::new(),
                    },
                    &n,
                );
                if ik.get(np + 1).is_some_and(|k| self.text(k) == "=") {
                    if let Some(e) = ik.get(np + 2).filter(|e| is_expr_node(e.kind())) {
                        return Stmt::Assign {
                            lhs: Expr::Sig(id),
                            rhs: self.lower_expr(e, env),
                            nba: false,
                        };
                    }
                }
                return Stmt::Null;
            }
        }
        self.lower_stmt(st, env)
    }

    pub(super) fn lower_stmt(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let span = s.span();
        let inner = self.lower_stmt_impl(s, env);
        Stmt::Spanned {
            span,
            inner: Box::new(inner),
        }
    }

    fn lower_stmt_impl(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        match s.kind() {
            SyntaxKind::SvaStmt => self.lower_sva_stmt(s, env),
            SyntaxKind::Block => self.lower_block(s, env),
            SyntaxKind::If => self.lower_if_stmt(s, env),
            SyntaxKind::Case => self.lower_case(s, env),
            SyntaxKind::StmtAssign => self.lower_stmt_assign(s, env),
            SyntaxKind::Decl => self.lower_decl_stmt(s, env),
            SyntaxKind::Foreach => self.lower_foreach(s, env),
            // `return expr;` in a function: set the return slot and stop.
            SyntaxKind::ReturnStmt if self.in_function => self.lower_return_stmt(s, env),
            SyntaxKind::Delay => self.lower_delay(s, env),
            SyntaxKind::Wait => self.lower_wait(s, env),
            SyntaxKind::For => self.lower_for_stmt(s, env),
            SyntaxKind::While => self.lower_while(s, env),
            SyntaxKind::Forever => self.lower_forever(s, env),
            SyntaxKind::DoWhile => self.lower_do_while(s, env),
            SyntaxKind::Repeat => self.lower_repeat(s, env),
            SyntaxKind::BreakStmt => Stmt::Break { depth: 1 },
            SyntaxKind::ContinueStmt => Stmt::Continue { depth: 1 },
            SyntaxKind::Assign => self.lower_proc_cont_assign(s, env),
            SyntaxKind::DeassignStmt => self.lower_deassign(s, env),
            SyntaxKind::SysCall => self.lower_syscall_stmt(s, env),
            _ => Stmt::Null,
        }
    }

    fn lower_block(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        self.local_scopes.push(HashMap::new());
        let body = real_children(s)
            .into_iter()
            .filter(|k| !matches!(k.kind(), SyntaxKind::Ident | SyntaxKind::Punct))
            .map(|k| self.lower_stmt(&k, env))
            .collect();
        self.local_scopes.pop();
        Stmt::Block(body)
    }

    /// Statement-level SVA: `assert (e) [else s];` lowers to the
    /// always-failing `sva_assert` check; assume/cover/expect are
    /// parsed but not simulated.
    fn lower_sva_stmt(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let kw = kids
            .iter()
            .find(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.text(k))
            .unwrap_or_default();
        if kw != "assert" {
            self.diags.push(Diagnostic::warning(
                "W0401",
                Some(s.span()),
                format!("`{}` statement is parsed but not simulated", kw),
            ));
            return Stmt::Null;
        }
        let expr = kids.iter().find(|k| is_expr_node(k.kind()));
        let els = kids.iter().find(|k| {
            !is_expr_node(k.kind()) && !matches!(k.kind(), SyntaxKind::Ident | SyntaxKind::Punct)
        });
        match expr {
            Some(e) => {
                let e = self.lower_expr(e, env);
                match els {
                    // `assert (e) else s;` == `if (!e) s;`
                    Some(st) => Stmt::If {
                        cond: Expr::Un {
                            op: UnOp::Not,
                            e: Box::new(e),
                        },
                        then: Box::new(self.lower_stmt(st, env)),
                        els: None,
                    },
                    None => Stmt::SysCall {
                        name: "sva_assert".to_string(),
                        args: vec![e],
                        shapes: Vec::new(),
                    },
                }
            }
            None => {
                self.err(s.span(), "malformed assert statement");
                Stmt::Null
            }
        }
    }

    fn lower_if_stmt(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let cond_node = kids.iter().find(|k| is_expr_node(k.kind()));
        let stmt_nodes: Vec<&SyntaxNode> = kids.iter().filter(|k| is_stmt_node(k.kind())).collect();
        let cond = cond_node
            .map(|c| self.lower_expr(c, env))
            .unwrap_or_else(|| Expr::Lit(Value::from_u64(1, 0)));
        let then = stmt_nodes
            .first()
            .map(|b| Box::new(self.lower_stmt(b, env)))
            .unwrap_or_else(|| Box::new(Stmt::Null));
        let els = stmt_nodes.get(1).map(|b| Box::new(self.lower_stmt(b, env)));
        Stmt::If { cond, then, els }
    }

    /// Block-level declaration (`int x = 3;` inside begin/end):
    /// allocate a hidden signal, then lower any init as an assignment.
    fn lower_decl_stmt(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let dk = real_children(s);
        let width = self.decl_width(&dk, env);
        let tname = self.decl_type_name(&dk);
        let mut inits = Vec::new();
        for (i, k) in dk.iter().enumerate() {
            if k.kind() == SyntaxKind::Name {
                self.decl_signal_and_init(&dk, i, k, width, tname.as_deref(), env, &mut inits);
            }
        }
        if inits.is_empty() {
            Stmt::Null
        } else if inits.len() == 1 {
            expect_invariant!(inits.pop(), "checked inits.len() == 1")
        } else {
            Stmt::Block(inits)
        }
    }

    /// Register one declared name (hidden signal, mem/type bookkeeping) and
    /// collect its `= expr` initializer, if any.
    #[allow(clippy::too_many_arguments)]
    fn decl_signal_and_init(
        &mut self,
        dk: &[SyntaxNode],
        i: usize,
        k: &SyntaxNode,
        width: usize,
        tname: Option<&str>,
        env: &HashMap<String, Value>,
        inits: &mut Vec<Stmt>,
    ) {
        let n = self.text(k);
        let mem = dk.get(i + 1).and_then(|r| {
            if r.kind() == SyntaxKind::Range {
                Some(self.range_depth(r, env))
            } else {
                None
            }
        });
        let id = self.alloc_statement_signal(
            SignalIr {
                name: n.clone(),
                width,
                kind: SigKind::Wire,
                init: None,
                mem,
                signed: false,
                origin: crate::ir::SignalOrigin::Normal,
                res_fn: None,
                dims: Vec::new(),
            },
            &n,
        );
        if mem.is_some() {
            self.sig_is_mem.insert(id);
        }
        if let Some(t) = tname {
            self.sig_types.insert(id, t.to_string());
        }
        // `= expr` init?
        if dk.get(i + 1).is_some_and(|k| self.text(k) == "=") {
            if let Some(e) = dk.get(i + 2).filter(|e| is_expr_node(e.kind())) {
                inits.push(Stmt::Assign {
                    lhs: Expr::Sig(id),
                    rhs: self.lower_expr(e, env),
                    nba: false,
                });
            }
        }
    }

    fn lower_return_stmt(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let e = kids.iter().find(|k| is_expr_node(k.kind()));
        Stmt::Return(Box::new(
            e.map(|e| self.lower_expr(e, env))
                .unwrap_or_else(|| Expr::Lit(Value::from_u64(1, 0))),
        ))
    }

    fn lower_delay(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let value = kids.iter().find(|k| is_expr_node(k.kind()));
        let stmt = kids.iter().find(|k| is_stmt_node(k.kind()));
        let time_fs = value
            .map(|v| self.lower_expr(v, env))
            .and_then(|e| const_eval(&e, env))
            .and_then(|v| v.to_u64())
            .map(|t| t * self.time_unit_fs)
            .unwrap_or(0);
        let stmt = stmt
            .map(|b| Box::new(self.lower_stmt(b, env)))
            .unwrap_or_else(|| Box::new(Stmt::Null));
        Stmt::Delay { time_fs, stmt }
    }

    fn lower_wait(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let sens_node = kids.iter().find(|k| k.kind() == SyntaxKind::SensList);
        // `wait (expr)` (IEEE 1800 9.4.4) — a condition, not a sensitivity
        // list: block until the expression evaluates true.
        if sens_node.is_none() {
            if let Some(e) = kids.iter().find(|k| is_expr_node(k.kind())) {
                let cond = self.lower_expr(e, env);
                // Wake on any edge of the condition's signals (the VHDL
                // `wait until` edge derivation); the condition itself is
                // re-evaluated at each wake.
                let sens = crate::vhdl_lower::edges_from_cond(&cond).unwrap_or_default();
                return Stmt::WaitUntil {
                    cond: Some(cond),
                    sens,
                    timeout: None,
                };
            }
        }
        let body = kids
            .iter()
            .find(|k| is_stmt_node(k.kind()) && k.kind() != SyntaxKind::SensList);
        let edges = match sens_node.map(|sl| self.lower_sens_list(sl, env)) {
            Some(Sens::List(es)) => es,
            _ => Vec::new(),
        };
        let body = body
            .map(|b| Box::new(self.lower_stmt(b, env)))
            .unwrap_or_else(|| Box::new(Stmt::Null));
        Stmt::Wait { sens: edges, body }
    }

    fn lower_case(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        // casex: x AND z bits in the case ITEMS are don't-cares; casez: z
        // only (IEEE 1800 §12.5.1). Translated to VDASH wildcard bits in the
        // item literals, which the matching-case evaluator already honors.
        let head = self.text(s);
        let wildcard = if head.starts_with("casex") {
            Some(true)
        } else if head.starts_with("casez") {
            Some(false)
        } else {
            None
        };
        let expr = kids
            .iter()
            .find(|k| is_expr_node(k.kind()))
            .map(|k| self.lower_expr(k, env))
            .unwrap_or_else(|| Expr::Lit(Value::from_u64(1, 0)));
        let mut items = Vec::new();
        let mut default = None;
        for item in kids.iter().filter(|k| k.kind() == SyntaxKind::CaseItem) {
            let ik = real_children(item);
            let is_default = ik
                .iter()
                .any(|k| k.kind() == SyntaxKind::Ident && self.text(k) == "default");
            let conds = ik
                .iter()
                .filter(|k| is_expr_node(k.kind()))
                .map(|k| self.lower_expr(k, env))
                .map(|c| match wildcard {
                    Some(include_x) => wildcard_case_lit(&c, include_x),
                    None => c,
                })
                .collect::<Vec<_>>();
            let body = ik
                .iter()
                .find(|k| is_stmt_node(k.kind()))
                .map(|k| self.lower_stmt(k, env))
                .unwrap_or(Stmt::Null);
            if is_default {
                default = Some(Box::new(body));
            } else {
                items.push((conds, body));
            }
        }
        Stmt::Case {
            expr,
            items,
            default,
            matching: wildcard.is_some(),
        }
    }

    fn lower_syscall_stmt(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let name = kids
            .first()
            .map(|k| self.text(k).trim_start_matches('$').to_string())
            .unwrap_or_default();
        let args = kids[1..]
            .iter()
            .filter(|k| is_expr_node(k.kind()))
            .map(|k| self.lower_expr(k, env))
            .collect();
        Stmt::SysCall {
            name,
            args,
            shapes: Vec::new(),
        }
    }
}

/// casex/casez item literal: x bits (casex only) and z bits become VDASH
/// don't-care markers, which the matching-case evaluator treats as
/// wildcards. Non-literal item expressions pass through unchanged.
fn wildcard_case_lit(e: &Expr, include_x: bool) -> Expr {
    let Expr::Lit(v) = e else {
        return e.clone();
    };
    let mut w = v.clone();
    for i in 0..w.width() {
        let b = w.bit(i);
        if b == VZ || (include_x && b == VX) {
            w.set_bit(i, VDASH);
        }
    }
    Expr::Lit(w)
}
