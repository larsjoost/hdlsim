//! Loop statement lowering: `foreach` (desugared to an indexed `for` over
//! `$array_size`), `for`, `while`, `forever`, `do..while`, and `repeat`.
//! Split out of `verilog_lower.rs` (statements) to keep the modules at the
//! module-size standard.

use std::collections::HashMap;

use super::{is_expr_node, is_stmt_node, real_children, Lower};
use crate::ir::{Expr, SigId, SigKind, SignalIr, Stmt};
use crate::value::{BinOp, Value};
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::kinds::SyntaxKind;

impl<'a> Lower<'a> {
    /// `foreach (arr[i]) body` → `for (i = 0; i < arr.size(); i++) body`.
    /// Multi-index `foreach (mem[i, j])` over a statically sized
    /// multi-dimensional array becomes nested const-bound loops, one per
    /// index variable.
    pub(super) fn lower_foreach(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let expr_nodes: Vec<&SyntaxNode> = kids.iter().filter(|k| is_expr_node(k.kind())).collect();
        let body_node = kids.iter().find(|k| is_stmt_node(k.kind())).cloned();
        let (arr_node, idx_names) = self.foreach_header(&expr_nodes);
        let Some(arr_node) = arr_node else {
            self.err(s.span(), "foreach needs an array");
            return Stmt::Null;
        };
        let mut idxs: Vec<SigId> = Vec::new();
        for n in &idx_names {
            let id = self.alloc_statement_signal(
                SignalIr {
                    name: format!("{}{}", crate::internal_names::FOREACH_PREFIX, n),
                    width: 32,
                    kind: SigKind::Wire,
                    init: None,
                    mem: None,
                    signed: false,
                    origin: crate::ir::SignalOrigin::Hidden,
                    res_fn: None,
                    dims: Vec::new(),
                },
                n,
            );
            idxs.push(id);
        }
        let arr = self.lower_expr(&arr_node, env);
        let body = body_node
            .map(|b| Box::new(self.lower_stmt(&b, env)))
            .unwrap_or_else(|| Box::new(Stmt::Null));
        let dims = match &arr {
            Expr::Sig(id) => self.sig_dims.get(id).cloned(),
            _ => None,
        };
        let multi = idxs.len() > 1;
        if multi && dims.as_ref().is_none_or(|d| d.len() != idxs.len()) {
            self.err(
                s.span(),
                "foreach with multiple indices needs a statically sized multi-dimensional array"
                    .to_string(),
            );
        }
        let mut stmt = body;
        for (k, id) in idxs.iter().enumerate().rev() {
            let bound = foreach_bound(multi, dims.as_deref(), k, &arr);
            stmt = Box::new(foreach_loop(Expr::Sig(*id), bound, stmt));
        }
        *stmt
    }

    /// Split the foreach header into the array node and the index names:
    /// either one expression-shaped `Index[arr, i]` node, or an array
    /// expression followed by a standalone `Index[i, j]` node.
    fn foreach_header(&self, expr_nodes: &[&SyntaxNode]) -> (Option<SyntaxNode>, Vec<String>) {
        match expr_nodes {
            [h] if h.kind() == SyntaxKind::Index => {
                let hk = real_children(h);
                let iexprs: Vec<&SyntaxNode> =
                    hk.iter().filter(|k| is_expr_node(k.kind())).collect();
                let arr = iexprs.first().map(|n| (*n).clone());
                (arr, self.foreach_index_names(&iexprs[1..]))
            }
            [base, idx] if idx.kind() == SyntaxKind::Index => {
                let ik = real_children(idx);
                let iexprs: Vec<&SyntaxNode> =
                    ik.iter().filter(|k| is_expr_node(k.kind())).collect();
                (Some((*base).clone()), self.foreach_index_names(&iexprs))
            }
            [base] => (Some((*base).clone()), vec!["i".to_string()]),
            _ => (None, vec!["i".to_string()]),
        }
    }

    /// Index variable names of a foreach header, defaulting to `i0`, `i1`, …
    /// for non-name expressions.
    fn foreach_index_names(&self, exprs: &[&SyntaxNode]) -> Vec<String> {
        exprs
            .iter()
            .enumerate()
            .map(|(k, n)| {
                if n.kind() == SyntaxKind::Name {
                    self.text(n)
                } else {
                    format!("i{}", k)
                }
            })
            .collect()
    }

    pub(super) fn lower_for_stmt(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        self.local_scopes.push(HashMap::new());
        let kids = real_children(s);
        let stmts: Vec<&SyntaxNode> = kids.iter().filter(|k| is_stmt_node(k.kind())).collect();
        // Lower the init first: `for (int i = 0; ...)` declares `i`,
        // which the condition, step and body reference.
        let init = stmts
            .first()
            .map(|st| self.lower_for_init(st, env))
            .unwrap_or(Stmt::Null);
        let cond = kids
            .iter()
            .find(|k| is_expr_node(k.kind()))
            .map(|c| self.lower_expr(c, env))
            .unwrap_or_else(|| Expr::Lit(Value::from_u64(1, 1)));
        let stmt = if stmts.len() >= 3 {
            Stmt::For {
                init: Box::new(init),
                cond,
                step: Box::new(self.lower_stmt(stmts[1], env)),
                body: Box::new(self.lower_stmt(stmts[2], env)),
            }
        } else {
            Stmt::Null
        };
        self.local_scopes.pop();
        stmt
    }

    /// Desugar `while (c) body` into a For loop with no init/step.
    pub(super) fn lower_while(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let cond = kids
            .iter()
            .find(|k| is_expr_node(k.kind()))
            .map(|c| self.lower_expr(c, env))
            .unwrap_or_else(|| Expr::Lit(Value::from_u64(1, 1)));
        let body = kids
            .iter()
            .find(|k| is_stmt_node(k.kind()))
            .map(|b| Box::new(self.lower_stmt(b, env)))
            .unwrap_or_else(|| Box::new(Stmt::Null));
        Stmt::For {
            init: Box::new(Stmt::Null),
            cond,
            step: Box::new(Stmt::Null),
            body,
        }
    }

    pub(super) fn lower_forever(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let body = kids
            .iter()
            .find(|k| is_stmt_node(k.kind()))
            .map(|b| Box::new(self.lower_stmt(b, env)))
            .unwrap_or_else(|| Box::new(Stmt::Null));
        Stmt::For {
            init: Box::new(Stmt::Null),
            cond: Expr::Lit(Value::from_u64(1, 1)),
            step: Box::new(Stmt::Null),
            body,
        }
    }

    /// `do body while (c)` = body; while (c) body;
    pub(super) fn lower_do_while(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let stmts: Vec<&SyntaxNode> = kids.iter().filter(|k| is_stmt_node(k.kind())).collect();
        let cond = kids
            .iter()
            .find(|k| is_expr_node(k.kind()))
            .map(|c| self.lower_expr(c, env))
            .unwrap_or_else(|| Expr::Lit(Value::from_u64(0, 1)));
        match stmts.first() {
            Some(b) => {
                let body = self.lower_stmt(b, env);
                Stmt::Block(vec![
                    body.clone(),
                    Stmt::For {
                        init: Box::new(Stmt::Null),
                        cond,
                        step: Box::new(Stmt::Null),
                        body: Box::new(body),
                    },
                ])
            }
            None => Stmt::Null,
        }
    }

    pub(super) fn lower_repeat(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Stmt {
        let kids = real_children(s);
        let count = kids
            .iter()
            .find(|k| is_expr_node(k.kind()))
            .map(|c| self.lower_expr(c, env))
            .unwrap_or_else(|| Expr::Lit(Value::from_u64(0, 32)));
        let body = kids
            .iter()
            .find(|k| is_stmt_node(k.kind()))
            .map(|b| Box::new(self.lower_stmt(b, env)))
            .unwrap_or_else(|| Box::new(Stmt::Null));
        Stmt::Repeat { count, body }
    }
}

/// The loop bound of foreach index `k`: `$array_size(arr)` for the
/// single-index form, the per-dimension constant for multi-index foreach.
fn foreach_bound(multi: bool, dims: Option<&[(i64, i64)]>, k: usize, arr: &Expr) -> Expr {
    if multi {
        dims.and_then(|d| d.get(k))
            .map(|(a, b)| Expr::Lit(Value::from_u64(32, (a - b).unsigned_abs() + 1)))
            .unwrap_or_else(|| Expr::Lit(Value::from_u64(32, 1)))
    } else {
        Expr::Call {
            name: crate::internal_names::FUNC_ARRAY_SIZE.to_string(),
            args: vec![arr.clone()],
            shapes: Vec::new(),
        }
    }
}

/// The desugared `for` loop for `foreach`: index from 0 up to `bound`
/// (`$array_size(arr)` or a per-dimension constant), stepping by one.
fn foreach_loop(idx: Expr, bound: Expr, body: Box<Stmt>) -> Stmt {
    Stmt::For {
        init: Box::new(Stmt::Assign {
            lhs: idx.clone(),
            rhs: Expr::Lit(Value::from_u64(32, 0)),
            nba: false,
        }),
        cond: Expr::Bin {
            op: BinOp::Lt,
            l: Box::new(idx.clone()),
            r: Box::new(bound),
        },
        step: Box::new(Stmt::Assign {
            lhs: idx.clone(),
            rhs: Expr::Bin {
                op: BinOp::Add,
                l: Box::new(idx),
                r: Box::new(Expr::Lit(Value::from_u64(32, 1))),
            },
            nba: false,
        }),
        body,
    }
}
