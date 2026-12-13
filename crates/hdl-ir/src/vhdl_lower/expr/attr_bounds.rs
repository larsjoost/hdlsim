//! Signal attribute bounds: dimension folds on frame slots and signals
//! (`sig'length`/`'left`/`'right`/`'low`/`'high`), the unsized-slot
//! fallback (formals and dynamic-width locals resolve from the bound
//! value at runtime), and the shape-bound slot bounds read from the
//! hidden shape slots in element units. Split out of `attr_expr.rs` to
//! keep the module under the size baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Dimension attribute on a signal: unconstrained ports carry the
    /// attribute to runtime; formals and not-yet-sized signals evaluate
    /// the bound value's width; everything else folds statically.
    pub(super) fn sig_dim_attr(&self, id: SigId, attr: &str) -> Expr {
        if self.uncon_ports.contains(&id) {
            // Width known only after port connection.
            return Expr::SigAttr {
                sig: id,
                attr: sig_attr_name(attr),
            };
        }
        let dims = self.sig_dims.get(&id);
        let mem_w = self.mems.get(&id).copied();
        let sig_w = self.sig_width.get(&id).copied();
        // Subprogram formals are sized by the call's
        // actuals; a stale `sig_width`/`sig_dims` entry
        // left by a previously lowered subprogram under
        // the same slot id must not bake a constant.
        // Dynamic-width locals (`variable v : signed(len-1
        // downto 0)` off a formal) re-fold per call — their
        // registration width is a fallback, so `'length`
        // must resolve at runtime from the live frame value.
        if self.fn_formals.contains(&id)
            || self.sig_dynw.contains_key(&id)
            || (dims.is_none() && mem_w.is_none() && sig_w.is_none())
        {
            return self.unsized_sig_attr(id, attr);
        }
        // Arrays: element count = product of dimension sizes
        // (sig_dims when present, else mem depth); vectors: bit
        // width. `low` is the first dimension's left.
        let n: usize = dims
            .and_then(|d| {
                if d.is_empty() {
                    None
                } else {
                    Some(d.iter().map(|(_, s)| (*s).max(1)).product::<usize>())
                }
            })
            .or(mem_w)
            .or(sig_w)
            .unwrap_or(1);
        let lo: i64 = dims.and_then(|d| d.first().map(|(l, _)| *l)).unwrap_or(0);
        // 'left/'right follow the declared range's direction (LRM 1076
        // §16.2.2: the leftmost/rightmost bound); the recorded direction
        // defaults to descending (`downto`, the builtin-vector convention).
        let asc = self.sig_asc.get(&id).map(|&(_, a)| a).unwrap_or(false);
        let hi = (lo + n as i64 - 1).max(0) as u64;
        let v = match attr {
            "length" => n as u64,
            "high" => hi,
            "low" => lo.max(0) as u64,
            "left" => {
                if asc {
                    lo.max(0) as u64
                } else {
                    hi
                }
            }
            _ => {
                if asc {
                    hi
                } else {
                    lo.max(0) as u64
                } // right
            }
        };
        Expr::Lit(Value::from_u64(32, v))
    }

    /// Function formals and other not-yet-sized
    /// signals: the width is only known from the
    /// bound value at runtime (`arg'length` inside
    /// an unconstrained-function body). A baked
    /// constant truncated
    /// `conv_unsigned(count, arg'length)` to a
    /// 1-bit shift count. `length` is an element
    /// count, but the runtime and const-eval both
    /// evaluate `SigAttr` as the bound value's bit
    /// width — divide by the element width
    /// (`string`: 8) right here, where the element
    /// width is known.
    fn unsized_sig_attr(&self, id: SigId, attr: &str) -> Expr {
        // A shape-bound slot (an unconstrained formal, or a local sharing
        // `arg`'s range via `v : arr_t(arg'range)`) resolves every index
        // bound from the hidden shape slots at runtime, in element units —
        // not from the live bit width, which would report bounds in bits
        // (`arr_t(arg'range)` over a 3-element array of 64-bit reals must
        // have 'left 0, not 191).
        if matches!(attr, "left" | "right" | "low" | "high") {
            if let Some(&(lo_slot, asc_slot)) = self.formal_dyn.get(&id) {
                return self.shape_slot_bound(id, attr, lo_slot, asc_slot);
            }
        }
        // 'left/'right need the declared range's direction and low bound:
        // the runtime only knows the live bit width, so rebuild the bound
        // from the `length` SigAttr plus the statically folded low bound.
        // Without a recorded direction (an unconstrained formal) the old
        // width-based approximation stands.
        if attr == "left" || attr == "right" {
            if let Some(&(lo, asc)) = self.sig_asc.get(&id) {
                let lo = lo.max(0) as u64;
                // The low-bound end is the static literal; the other end is
                // `lo + n - 1`, i.e. length + lo - 1 with the live length.
                let static_end = Expr::Lit(Value::from_u64(32, lo));
                let live_end = Expr::Bin {
                    op: BinOp::Sub,
                    l: Box::new(Expr::Bin {
                        op: BinOp::Add,
                        l: Box::new(Expr::SigAttr {
                            sig: id,
                            attr: "length",
                        }),
                        r: Box::new(Expr::Lit(Value::from_u64(32, lo))),
                    }),
                    r: Box::new(Expr::Lit(Value::from_u64(32, 1))),
                };
                let want_static_end = if attr == "left" { asc } else { !asc };
                return if want_static_end {
                    static_end
                } else {
                    live_end
                };
            }
        }
        let sa = Expr::SigAttr {
            sig: id,
            attr: sig_attr_name(attr),
        };
        if attr == "length" {
            let ew = self.sig_elem.get(&id).copied().unwrap_or(1);
            if ew > 1 {
                return Expr::Bin {
                    op: BinOp::Div,
                    l: Box::new(sa),
                    r: Box::new(Expr::Lit(Value::from_u64(32, ew as u64))),
                };
            }
        }
        sa
    }

    /// Index-bound expression of a shape-bound slot: reads the hidden
    /// shape slots (the actual's low bound and direction, bound per call)
    /// instead of the live bit width. The element count divides the live
    /// `length` (bits) by the element width, so `'low`/`'high` report the
    /// declared range in element units; `'left`/`'right` pick the end per
    /// the bound direction under a `Cond` on the ascending slot.
    fn shape_slot_bound(&self, id: SigId, attr: &str, lo_slot: SigId, asc_slot: SigId) -> Expr {
        let ew = self.sig_elem.get(&id).copied().unwrap_or(1).max(1) as u64;
        let len = Expr::SigAttr {
            sig: id,
            attr: "length",
        };
        let elems = if ew > 1 {
            Expr::Bin {
                op: BinOp::Div,
                l: Box::new(len),
                r: Box::new(Expr::Lit(Value::from_u64(32, ew))),
            }
        } else {
            len
        };
        let lo = Expr::Sig(lo_slot);
        let hi = Expr::Bin {
            op: BinOp::Sub,
            l: Box::new(Expr::Bin {
                op: BinOp::Add,
                l: Box::new(lo.clone()),
                r: Box::new(elems),
            }),
            r: Box::new(Expr::Lit(Value::from_u64(32, 1))),
        };
        let asc = Expr::Sig(asc_slot);
        let pick = |t: Expr, e: Expr| Expr::Cond {
            c: Box::new(asc.clone()),
            t: Box::new(t),
            e: Box::new(e),
        };
        match attr {
            "low" => lo,
            "high" => hi,
            "left" => pick(lo, hi),
            _ => pick(hi, lo), // right
        }
    }
}

/// The five foldable signal attribute names pass through unchanged (the
/// arm guard already restricts `attr` to these).
fn sig_attr_name(attr: &str) -> &'static str {
    match attr {
        "length" => "length",
        "high" => "high",
        "low" => "low",
        "left" => "left",
        _ => "right",
    }
}
