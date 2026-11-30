//! Extended expression lowering kept out of `expr.rs` (module-size
//! standard): multi-dimensional array indexing (flattened to one index over
//! the product depth recorded at declaration) and the `matches` wildcard
//! operator.

use std::collections::HashMap;

use super::{is_expr_node, real_children, Lower};
use crate::ir::Expr;
use crate::value::{BinOp, Value};
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::kinds::SyntaxKind;

impl<'a> Lower<'a> {
    pub(super) fn lower_index_expr(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) -> Expr {
        let kids = real_children(e);
        let exprs: Vec<&SyntaxNode> = kids.iter().filter(|k| is_expr_node(k.kind())).collect();
        if exprs.len() >= 2 {
            if let Some(flat) = self.flatten_multi_idx(&exprs, env) {
                return flat;
            }
            if exprs.len() == 2 {
                return Expr::Idx {
                    e: Box::new(self.lower_expr(exprs[0], env)),
                    i: Box::new(self.lower_expr(exprs[1], env)),
                };
            }
        }
        Expr::Lit(Value::x(1))
    }

    /// `mem[i][j]` / `mem[i, j]` on a multi-dimensional unpacked array is
    /// flattened to a single index `mem[i*s1 + j]` over the product depth
    /// recorded at declaration; returns None for plain 1-D indexing.
    fn flatten_multi_idx(
        &mut self,
        exprs: &[&SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> Option<Expr> {
        let (base, idxs) = idx_chain(exprs)?;
        if idxs.is_empty() || base.kind() != SyntaxKind::Name {
            return None;
        }
        let id = self.sig_id(&self.text(&base))?;
        let dims = self.sig_dims.get(&id)?.clone();
        if dims.len() < 2 || dims.len() != idxs.len() {
            return None;
        }
        let strides = dim_strides(&dims);
        let mut flat = Expr::Lit(Value::from_u64(32, 0));
        for (k, idx_node) in idxs.iter().enumerate() {
            flat = Expr::Bin {
                op: BinOp::Add,
                l: Box::new(flat),
                r: Box::new(self.dim_term(idx_node, dims[k], strides[k], env)),
            };
        }
        Some(Expr::Idx {
            e: Box::new(Expr::Sig(id)),
            i: Box::new(flat),
        })
    }

    /// One index term of the flattened index: `(idx - off) * stride`.
    fn dim_term(
        &mut self,
        idx_node: &SyntaxNode,
        (hi, lo): (i64, i64),
        stride: i64,
        env: &HashMap<String, Value>,
    ) -> Expr {
        let off = lo.min(hi);
        let mut term = self.lower_expr(idx_node, env);
        if off != 0 {
            term = Expr::Bin {
                op: BinOp::Sub,
                l: Box::new(term),
                r: Box::new(Expr::Lit(Value::from_u64(32, off as u64))),
            };
        }
        if stride != 1 {
            term = Expr::Bin {
                op: BinOp::Mul,
                l: Box::new(term),
                r: Box::new(Expr::Lit(Value::from_u64(32, stride as u64))),
            };
        }
        term
    }

    /// `x matches p`: mask out the pattern's `?`/z bits, then a loose (case)
    /// equality of the masked operands — X bits in `x` at significant
    /// positions yield X, matching LRM semantics.
    pub(super) fn lower_matches(
        &mut self,
        kids: &[SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> Expr {
        let pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Ident && self.text(k) == "matches")
            .unwrap_or(0);
        let lhs_node = kids[..pos].iter().rev().find(|k| is_expr_node(k.kind()));
        let rhs_node = kids[pos + 1..].iter().find(|k| is_expr_node(k.kind()));
        let (Some(lhs_node), Some(rhs_node)) = (lhs_node, rhs_node) else {
            return Expr::Lit(Value::x(1));
        };
        let x = self.lower_expr(lhs_node, env);
        let pat_expr = self.lower_expr(rhs_node, env);
        let pat = self.ce(&pat_expr, env);
        let Some(pat) = pat else {
            self.err(
                rhs_node.span(),
                "`matches` pattern must be a constant expression".to_string(),
            );
            return Expr::Lit(Value::x(1));
        };
        let (mask, pat_masked) = match_mask(&pat);
        let x_w = Box::new(Expr::Resize {
            e: Box::new(x),
            width: pat.width(),
            signed: false,
        });
        let masked_pat = Expr::Bin {
            op: BinOp::BAnd,
            l: Box::new(Expr::Lit(pat_masked)),
            r: Box::new(Expr::Lit(mask.clone())),
        };
        Expr::Bin {
            op: BinOp::Eq,
            l: Box::new(Expr::Bin {
                op: BinOp::BAnd,
                l: x_w,
                r: Box::new(Expr::Lit(mask)),
            }),
            r: Box::new(masked_pat),
        }
    }
}

/// `matches` pattern → (mask, pattern with wildcards zeroed): a bit is
/// significant where the pattern is 0/1, wildcard where it is x/z/?.
fn match_mask(pat: &Value) -> (Value, Value) {
    use crate::value::{V0, V1};
    let mut mask = Vec::with_capacity(pat.width());
    let mut sig = Vec::with_capacity(pat.width());
    for i in 0..pat.width() {
        let b = pat.bit(i);
        if b == V0 || b == V1 {
            mask.push(V1);
            sig.push(b);
        } else {
            mask.push(V0);
            sig.push(V0);
        }
    }
    (Value::from_bits(mask), Value::from_bits(sig))
}

/// Split an index expression into (base, indices in declaration order):
/// `mem[i, j]` is one node with several exprs, `mem[i][j]` is nested
/// postfix `Index` nodes.
fn idx_chain(exprs: &[&SyntaxNode]) -> Option<(SyntaxNode, Vec<SyntaxNode>)> {
    let mut idxs: Vec<SyntaxNode> = Vec::new();
    let mut base = (*exprs.first()?).clone();
    if exprs.len() > 2 {
        idxs.extend(exprs[1..].iter().map(|n| (*n).clone()));
    } else {
        idxs.push((*exprs[1]).clone());
        while base.kind() == SyntaxKind::Index {
            let bk = real_children(&base);
            let bexprs: Vec<&SyntaxNode> = bk.iter().filter(|k| is_expr_node(k.kind())).collect();
            if bexprs.len() != 2 {
                return None;
            }
            idxs.push(bexprs[1].clone());
            base = bexprs[0].clone();
        }
        idxs.reverse();
    }
    Some((base, idxs))
}

/// Per-dimension strides of a flattened index: `stride[k]` = product of the
/// sizes of the dimensions after `k`.
fn dim_strides(dims: &[(i64, i64)]) -> Vec<i64> {
    let mut strides = vec![1i64; dims.len()];
    for k in (0..dims.len() - 1).rev() {
        let (a, b) = dims[k + 1];
        strides[k] = strides[k + 1] * ((a - b).unsigned_abs() as i64 + 1);
    }
    strides
}
