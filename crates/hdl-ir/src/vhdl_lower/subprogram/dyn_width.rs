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
    pub(in crate::vhdl_lower) fn dyn_width_expr(
        &mut self,
        tm: &SyntaxNode,
        c: &SyntaxNode,
        dyn_inits: &HashMap<SigId, Expr>,
    ) -> Expr {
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
        // A multi-dimensional constraint's bit width is the product of the
        // per-dimension counts (each resolved at frame time), times the
        // element width — the same flat layout the 2-D element addressing
        // folds to. Any dimension that cannot resolve keeps the X fallback.
        let ranges: Vec<SyntaxNode> = real_children(c)
            .into_iter()
            .filter(|k| k.kind() == SyntaxKind::Range)
            .collect();
        if ranges.len() > 1 {
            return self.multi_dim_width(&ranges, dyn_inits, elem);
        }
        let r = match self.dyn_range_of(c) {
            Ok(r) => r,
            Err(done) => return done,
        };
        if let Some(e) = self.dyn_attr_length(&r, elem as u64) {
            return e;
        }
        self.single_dim_width(&r, dyn_inits, elem)
    }

    /// The multi-dimension arm of [`Self::dyn_width_expr`]: the product of
    /// the per-dimension counts, times the element width. Any dimension
    /// that cannot resolve keeps the X fallback.
    fn multi_dim_width(
        &mut self,
        ranges: &[SyntaxNode],
        dyn_inits: &HashMap<SigId, Expr>,
        elem: usize,
    ) -> Expr {
        let mut total: Option<Expr> = None;
        for r in ranges {
            let Some((hi, lo)) = self.dyn_range_bounds(r, dyn_inits) else {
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
            total = Some(match total {
                None => count,
                Some(t) => Expr::Bin {
                    op: BinOp::Mul,
                    l: Box::new(t),
                    r: Box::new(count),
                },
            });
        }
        let Some(counts) = total else {
            return Expr::Lit(Value::x(32));
        };
        Expr::Bin {
            op: BinOp::Mul,
            l: Box::new(counts),
            r: Box::new(Expr::Lit(Value::from_u64(32, elem as u64))),
        }
    }

    /// The single-dimension arm of [`Self::dyn_width_expr`]: the count
    /// (hi − lo + 1) times the element width.
    fn single_dim_width(
        &mut self,
        r: &SyntaxNode,
        dyn_inits: &HashMap<SigId, Expr>,
        elem: usize,
    ) -> Expr {
        let Some((hi, lo)) = self.dyn_range_bounds(r, dyn_inits) else {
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
    fn dyn_attr_length(&mut self, r: &SyntaxNode, elem: u64) -> Option<Expr> {
        let expr_nodes: Vec<SyntaxNode> = real_children(r)
            .into_iter()
            .filter(|k| is_expr_node(k.kind()))
            .collect();
        if expr_nodes.len() != 1 {
            return None;
        }
        let raw = self.text(&expr_nodes[0]);
        // An optional trailing dimension parameter (`grid'range(2)`) selects
        // one dimension of a multi-dimensional base; without it the extent
        // is dimension 1's.
        let (head, dim) = match raw.rfind('(') {
            Some(open) if raw.ends_with(')') => {
                let inner = raw[open + 1..raw.len() - 1].trim();
                match inner.parse::<usize>() {
                    Ok(d) if d >= 1 => (&raw[..open], d - 1),
                    _ => (&raw[..], 0),
                }
            }
            _ => (&raw[..], 0),
        };
        let tl = head.to_ascii_lowercase();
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
        let base = head[..head.len() - attr_len].trim();
        let id = self.sig_id(base)?;
        Some(self.attr_count_width(id, elem, dim))
    }

    /// Bit-width expression of an attribute-range local over base `id`.
    /// `elem` is the LOCAL's element width. A base with a different element
    /// width (`float_array_t(arg'range)` over a `real_array_t` formal)
    /// must scale: count = base extent / base element width, local bits =
    /// count x elem — the raw `SigAttr length` would hand the local the
    /// base's bit width and every element write past the first would fall
    /// outside the slot (dropped writes / X). A shape-bound base carries
    /// its element count in dim slot 0, which avoids the division.
    /// `dim` selects the dimension (`grid'range(2)` → dim 1): dimension 0
    /// of a whole 1-D object is the flat length; a later dimension of a
    /// shape-bound formal reads its own hidden size slot (the count is
    /// bound per call — `fill_hidden`), so local bits = count x elem.
    fn attr_count_width(&self, id: SigId, elem: u64, dim: usize) -> Expr {
        let base_elem = self.sig_elem.get(&id).copied().unwrap_or(1).max(1) as u64;
        if dim > 0 {
            if let Some(n) = self
                .formal_dims
                .get(&id)
                .and_then(|d| d.get(dim))
                .map(|(_, n)| *n)
            {
                return Expr::Bin {
                    op: BinOp::Mul,
                    l: Box::new(Expr::Sig(n as SigId)),
                    r: Box::new(Expr::Lit(Value::from_u64(32, elem))),
                };
            }
            // No per-dim count is available (the base is not shape-bound
            // for this dimension) — the fold cannot know the width.
            return Expr::Lit(Value::x(32));
        }
        if base_elem == elem {
            return Expr::SigAttr {
                sig: id,
                attr: "length",
            };
        }
        if let Some(n0) = self
            .formal_dims
            .get(&id)
            .and_then(|d| d.first())
            .map(|(_, n)| *n)
        {
            return Expr::Bin {
                op: BinOp::Mul,
                l: Box::new(Expr::Sig(n0 as SigId)),
                r: Box::new(Expr::Lit(Value::from_u64(32, elem))),
            };
        }
        Expr::Bin {
            op: BinOp::Mul,
            l: Box::new(Expr::Bin {
                op: BinOp::Div,
                l: Box::new(Expr::SigAttr {
                    sig: id,
                    attr: "length",
                }),
                r: Box::new(Expr::Lit(Value::from_u64(32, base_elem))),
            }),
            r: Box::new(Expr::Lit(Value::from_u64(32, elem))),
        }
    }

    /// Lower the Range's bound expressions and order them `(hi, lo)`: the
    /// `downto` keyword decides which bound is high; a single-bound form
    /// (`(expr)`) counts one element from 1. `None` on any other shape —
    /// the width falls back to X. References to dynamic fn-local constants
    /// are replaced by their initializer expressions: those slots only get
    /// values from body-prepended assignments, but the recorded width is
    /// re-folded at frame build, before the body runs.
    fn dyn_range_bounds(
        &mut self,
        r: &SyntaxNode,
        dyn_inits: &HashMap<SigId, Expr>,
    ) -> Option<(Expr, Expr)> {
        let env = self.consts.clone();
        let exprs: Vec<Expr> = real_children(r)
            .into_iter()
            .filter(|k| is_expr_node(k.kind()))
            .map(|k| subst_dyn_consts(&self.lower_expr(&k, &env), dyn_inits))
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

    /// Per-dimension `(lo, size)` width expressions of a local's runtime
    /// array constraint, for `slot_type_fold`'s flat element addressing:
    /// each Range contributes `(lo, hi - lo + 1)` (direction-independent
    /// count, the same shape `dyn_width_expr`'s width product folds). Empty
    /// when the constraint has no explicit ranges (a bare attribute range
    /// routes through the formal's shape slots instead).
    pub(in crate::vhdl_lower) fn fn_local_dim_pairs(
        &mut self,
        constraint: Option<&SyntaxNode>,
        dyn_inits: &HashMap<SigId, Expr>,
    ) -> Vec<(Expr, Expr)> {
        let Some(c) = constraint else {
            return Vec::new();
        };
        let ranges: Vec<SyntaxNode> = real_children(c)
            .into_iter()
            .filter(|k| k.kind() == SyntaxKind::Range)
            .collect();
        let mut out = Vec::new();
        for r in &ranges {
            let Some((hi, lo)) = self.dyn_range_bounds(r, dyn_inits) else {
                return Vec::new();
            };
            let size = Expr::Bin {
                op: BinOp::Add,
                l: Box::new(Expr::Bin {
                    op: BinOp::Sub,
                    l: Box::new(hi),
                    r: Box::new(lo.clone()),
                }),
                r: Box::new(Expr::Lit(Value::from_u64(32, 1))),
            };
            out.push((lo, size));
        }
        out
    }

    /// Re-emit an OTHERS aggregate initializer for a dynamic-width local:
    /// `Replicate { count: width_expr / element_bits, e: value }` — the
    /// initializer folds to the per-call constraint width instead of the
    /// registration fallback. `None` keeps the generic lowering (non-OTHERS
    /// aggregates, already-lowered inits).
    pub(in crate::vhdl_lower) fn dyn_others_init(
        &mut self,
        node: &SyntaxNode,
        wexpr: &Expr,
    ) -> Option<Expr> {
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

/// Replace references to dynamic fn-local constants with their initializer
/// expressions, recursively (a chain `constant cr := cd - 1; constant cs :=
/// cr + 1;` splices cs → cr + 1 → (cd - 1) + 1). Variants outside a bound
/// expression's shape pass through unchanged — the width fold then falls
/// back to the registration width, exactly as before.
fn subst_dyn_consts(e: &Expr, inits: &HashMap<SigId, Expr>) -> Expr {
    match e {
        Expr::Sig(id) => subst_sig(id, inits, e),
        Expr::Bin { op, l, r } => Expr::Bin {
            op: *op,
            l: Box::new(subst_dyn_consts(l, inits)),
            r: Box::new(subst_dyn_consts(r, inits)),
        },
        Expr::Un { op, e: inner } => Expr::Un {
            op: *op,
            e: Box::new(subst_dyn_consts(inner, inits)),
        },
        Expr::Cond { c, t, e: els } => Expr::Cond {
            c: Box::new(subst_dyn_consts(c, inits)),
            t: Box::new(subst_dyn_consts(t, inits)),
            e: Box::new(subst_dyn_consts(els, inits)),
        },
        Expr::Call { name, args, shapes } => Expr::Call {
            name: name.clone(),
            args: args.iter().map(|a| subst_dyn_consts(a, inits)).collect(),
            shapes: shapes.clone(),
        },
        Expr::Concat(parts) => {
            Expr::Concat(parts.iter().map(|p| subst_dyn_consts(p, inits)).collect())
        }
        Expr::Sel { e: inner, msb, lsb } => Expr::Sel {
            e: Box::new(subst_dyn_consts(inner, inits)),
            msb: Box::new(subst_dyn_consts(msb, inits)),
            lsb: Box::new(subst_dyn_consts(lsb, inits)),
        },
        Expr::Idx { e: inner, i } => Expr::Idx {
            e: Box::new(subst_dyn_consts(inner, inits)),
            i: Box::new(subst_dyn_consts(i, inits)),
        },
        Expr::ToInt(inner) => Expr::ToInt(subst1(inner, inits)),
        Expr::Signed(inner) => Expr::Signed(subst1(inner, inits)),
        Expr::Rising(inner) => Expr::Rising(subst1(inner, inits)),
        Expr::Falling(inner) => Expr::Falling(subst1(inner, inits)),
        Expr::Prev(inner) => Expr::Prev(subst1(inner, inits)),
        Expr::Resize {
            e: inner,
            width,
            signed,
        } => Expr::Resize {
            e: Box::new(subst_dyn_consts(inner, inits)),
            width: *width,
            signed: *signed,
        },
        Expr::Lit(_) | Expr::Real(_) | Expr::SigAttr { .. } => e.clone(),
        // Streaming/replicate/image forms do not occur in index bounds; keep
        // them verbatim rather than guess at their shape.
        _ => e.clone(),
    }
}

/// Single-child wrapper arm of `subst_dyn_consts`: splice the substitution
/// under the box.
fn subst1(inner: &Expr, inits: &HashMap<SigId, Expr>) -> Box<Expr> {
    Box::new(subst_dyn_consts(inner, inits))
}

/// The splice core: a reference to a dynamic local constant becomes its
/// initializer expression, re-substituted (chains splice transitively);
/// anything else keeps the original expression.
fn subst_sig(id: &SigId, inits: &HashMap<SigId, Expr>, orig: &Expr) -> Expr {
    match inits.get(id) {
        Some(init) => subst_dyn_consts(init, inits),
        None => orig.clone(),
    }
}
