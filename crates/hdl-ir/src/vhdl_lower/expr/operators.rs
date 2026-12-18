//! VHDL operator lowering: infix `BinExpr` (concatenation `&` and the
//! binary operators, with signed-compare marking) and prefix `UnaryExpr`
//! (with the `-literal` signed fold). Split out of `expr.rs` to keep every
//! function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    pub(super) fn lower_bin_expr(&mut self, e: &SyntaxNode, env: &HashMap<String, Value>) -> Expr {
        let kids = real_children(e);
        let exprs: Vec<&SyntaxNode> = kids.iter().filter(|k| is_expr_node(k.kind())).collect();
        let op_text: String = kids
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Punct || k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .collect::<Vec<_>>()
            .join("");
        if op_text == "&" && exprs.len() == 2 {
            // Concatenation.
            return Expr::Concat(vec![
                self.lower_expr(exprs[0], env),
                self.lower_expr(exprs[1], env),
            ]);
        }
        let Some(op) = vhdl_binop(&op_text) else {
            self.err(e.span(), format!("unsupported operator '{}'", op_text));
            return Expr::Lit(Value::x(1));
        };
        if exprs.len() == 2 {
            let le = self.lower_expr(exprs[0], env);
            let re = self.lower_expr(exprs[1], env);
            // A user-defined operator overload on record-typed operands
            // must run as a call: the kernel's flat BinOp would add the
            // packed record fields as one integer, which has no VHDL
            // meaning (and X data fields poison every bit — see the
            // decimal_t `+`/`*` pipeline case).
            if let Some(cname) = self.record_op_call_name(&op_text, exprs[0], exprs[1], &le, &re) {
                let nodes: Vec<SyntaxNode> = exprs.iter().map(|n| (*n).clone()).collect();
                let shapes = self.call_shape_binds(&cname, &[le.clone(), re.clone()], &nodes);
                return Expr::Call {
                    name: cname,
                    args: vec![le, re],
                    shapes,
                };
            }
            // Arithmetic operands of signed static type carry the flag (convert.rs).
            let op = self.short_circuit_logical(op, &op_text, &le, &re);
            let (le, re) = self.mark_arith_operands(op, le, re);
            if let Some(wrapped) = self.wrap_mixed_int_mul(op, &le, &re) {
                return wrapped;
            }
            self.mark_signed_compare(op, le, re)
        } else {
            Expr::Lit(Value::x(1))
        }
    }

    pub(super) fn lower_unary_expr(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) -> Expr {
        let kids = real_children(e);
        let op_text = kids
            .iter()
            .find(|k| k.kind() == SyntaxKind::Punct || k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .unwrap_or_default();
        let operand = kids.iter().find(|k| is_expr_node(k.kind()));
        let Some(op) = vhdl_unop(&op_text) else {
            self.err(
                e.span(),
                format!("unsupported unary operator '{}'", op_text),
            );
            return Expr::Lit(Value::x(1));
        };
        match operand {
            Some(o) => {
                let oe = self.lower_expr(o, env);
                // A user-defined operator overload on a record-typed
                // operand (e.g. `-` on a record field whose type is
                // itself a record) must run as a call: the kernel's flat
                // Un negates the packed record bits, which has no VHDL
                // meaning. This must precede the `-literal` fold below —
                // a record CONSTANT lowers to a literal, and folding
                // `-lit` two's-complements the packed fields.
                if let Some(cname) = self.record_unary_op_call_name(&op_text, o) {
                    let arg_nodes = [o.clone()];
                    let shapes =
                        self.call_shape_binds(&cname, std::slice::from_ref(&oe), &arg_nodes);
                    return Expr::Call {
                        name: cname,
                        args: vec![oe],
                        shapes,
                    };
                }
                // `-literal` is a signed universal integer: fold to a
                // signed-marked literal so ordered comparisons are
                // signed (`-1 >= 0` is false, not 4294967295 >= 0).
                // A real constant's 64 bits are an IEEE-754 pattern,
                // not an integer — negate the f64 (the integer path
                // turned `-MATH_PI` into the bit two's-complement
                // read as a real, 1.38e19, and the design's
                // angle-reduction walk never terminated).
                if op == UnOp::Neg {
                    if let Expr::Lit(v) = &oe {
                        if v.real {
                            if let Some(x) = v.to_f64() {
                                return Expr::Lit(Value::from_f64(-x));
                            }
                        } else if let Some(n) = v.to_u64() {
                            let w = v.width().max(1);
                            let mask = if w >= 64 { u64::MAX } else { (1u64 << w) - 1 };
                            let neg = (!(n & mask)).wrapping_add(1) & mask;
                            return Expr::Signed(Box::new(Expr::Lit(Value::from_u64(w, neg))));
                        }
                    }
                }
                Expr::Un {
                    op,
                    e: Box::new(oe),
                }
            }
            None => Expr::Lit(Value::x(1)),
        }
    }
}
