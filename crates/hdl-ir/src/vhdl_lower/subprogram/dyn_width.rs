//! Dynamic-width function-local machinery: the width expression for a
//! parameter-dependent local constraint (`variable v : unsigned(a'length-1
//! downto 0)`) and the OTHERS-aggregate initializer that folds to the
//! per-call constraint width. Split out of `subprogram.rs` to keep every
//! function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Bit-width expression for a local's formal-dependent index constraint:
    /// `string(1 to size)` → `size * 8`, `bit_vector(size-1 downto 0)` →
    /// `size` (element width follows `resolve_type`: `string` packs 8 bits
    /// per character, other vectors 1). Direction decides which bound is
    /// high; a null or reversed range still yields the (hi - lo + 1) shape
    /// the runtime assign would produce.
    pub(super) fn dyn_width_expr(&mut self, tm: &SyntaxNode, c: &SyntaxNode) -> Expr {
        let tn = self
            .kw(tm)
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        // Element width follows the declared type: `string` packs 8-bit
        // characters, a declared array's `TypeInfo::Array.elem` carries its
        // element width (an `integer` array element is 32 bits), unconstrained
        // vectors are bit arrays.
        let elem = self.array_elem_width(&tn).unwrap_or(1);
        let r = match self.dyn_range_of(c) {
            Ok(r) => r,
            Err(done) => return done,
        };
        if let Some(e) = self.dyn_attr_length(&r) {
            return e;
        }
        let Some((hi, lo)) = self.dyn_range_bounds(&r) else {
            return Expr::Lit(Value::x(32));
        };
        let count = Expr::Bin {
            op: BinOp::Add,
            l: Box::new(Expr::Bin {
                op: BinOp::Sub,
                l: Box::new(hi),
                r: Box::new(lo),
            }),
            r: Box::new(Expr::Lit(Value::from_u64(32, 1))),
        };
        Expr::Bin {
            op: BinOp::Mul,
            l: Box::new(count),
            r: Box::new(Expr::Lit(Value::from_u64(32, elem as u64))),
        }
    }

    /// The single dynamic constraint's Range node: a parenthesized group's
    /// nested Range, or the constraint itself when it carries none. `Err` is
    /// the finished expression for a multi-dimensional constraint (rare) —
    /// a dynamic width cannot represent it.
    fn dyn_range_of(&self, c: &SyntaxNode) -> Result<SyntaxNode, Expr> {
        let subs: Vec<SyntaxNode> = real_children(c)
            .into_iter()
            .filter(|k| k.kind() == SyntaxKind::Range)
            .collect();
        match subs.len() {
            0 => Ok(c.clone()),
            1 => Ok(subs.into_iter().next().unwrap_or_else(|| c.clone())),
            _ => Err(Expr::Lit(Value::x(32))),
        }
    }

    /// `variable x : real_array_t(coefficients'range)`: an attribute range
    /// names no bounds — the local spans the object's own extent. Its bit
    /// width is the actual's bit width (`SigAttr length`): same element
    /// width, so count x elem == the object's bits. A type-mark range folds
    /// statically and never reaches here. `None` when the range carries
    /// anything but a single `name'range`/`name'reverse_range` expression.
    fn dyn_attr_length(&mut self, r: &SyntaxNode) -> Option<Expr> {
        let expr_nodes: Vec<SyntaxNode> = real_children(r)
            .into_iter()
            .filter(|k| is_expr_node(k.kind()))
            .collect();
        if expr_nodes.len() != 1 {
            return None;
        }
        let raw = self.text(&expr_nodes[0]);
        let tl = raw.to_ascii_lowercase();
        let attr_len = if tl.ends_with("'reverse_range") {
            "'reverse_range".len()
        } else if tl.ends_with("'range") {
            "'range".len()
        } else {
            0
        };
        if attr_len == 0 {
            return None;
        }
        let base = raw[..raw.len() - attr_len].trim();
        self.sig_id(base).map(|id| Expr::SigAttr {
            sig: id,
            attr: "length",
        })
    }

    /// Lower the Range's bound expressions and order them `(hi, lo)`: the
    /// `downto` keyword decides which bound is high; a single-bound form
    /// (`(expr)`) counts one element from 1. `None` on any other shape —
    /// the width falls back to X.
    fn dyn_range_bounds(&mut self, r: &SyntaxNode) -> Option<(Expr, Expr)> {
        let env = self.consts.clone();
        let exprs: Vec<Expr> = real_children(r)
            .into_iter()
            .filter(|k| is_expr_node(k.kind()))
            .map(|k| self.lower_expr(&k, &env))
            .collect();
        match exprs.len() {
            2 if self.text(r).to_ascii_lowercase().contains("downto") => {
                Some((exprs[0].clone(), exprs[1].clone()))
            }
            2 => Some((exprs[1].clone(), exprs[0].clone())),
            1 => Some((exprs[0].clone(), Expr::Lit(Value::from_u64(32, 1)))),
            _ => None,
        }
    }

    /// Re-emit an OTHERS aggregate initializer for a dynamic-width local:
    /// `Replicate { count: width_expr / element_bits, e: value }` — the
    /// initializer folds to the per-call constraint width instead of the
    /// registration fallback. `None` keeps the generic lowering (non-OTHERS
    /// aggregates, already-lowered inits).
    pub(super) fn dyn_others_init(&mut self, node: &SyntaxNode, wexpr: &Expr) -> Option<Expr> {
        if node.kind() != SyntaxKind::Aggregate {
            return None;
        }
        let kids = real_children(node);
        if !kids.iter().any(|k| k.kind() == SyntaxKind::Others) {
            return None;
        }
        let val = kids.iter().rev().find(|k| is_expr_node(k.kind()))?;
        let inner = self.lower_expr(val, &self.consts.clone());
        let iw = match &inner {
            Expr::Lit(v) => v.width().max(1),
            _ => 1,
        };
        Some(Expr::Replicate {
            count: Box::new(Expr::Bin {
                op: BinOp::Div,
                l: Box::new(wexpr.clone()),
                r: Box::new(Expr::Lit(Value::from_u64(32, iw as u64))),
            }),
            e: Box::new(inner),
        })
    }
}
