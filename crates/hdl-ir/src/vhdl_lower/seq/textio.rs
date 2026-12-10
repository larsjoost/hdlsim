//! std.textio WRITE parameter binding for procedure call statements.

use super::*;

impl<'a> Lower<'a> {
    /// std.textio `WRITE` argument layout: named associations (`field => 6`,
    /// `justified => left`, `unit => ns`) bind to the formal order
    /// (L, VALUE, JUSTIFIED, FIELD, UNIT); JUSTIFIED defaults to RIGHT (the
    /// SIDE enum's second literal, 1) and FIELD to 0. A bare integer-literal
    /// VALUE is wrapped in `to_string` so it renders as decimal digits — a
    /// raw 32-bit literal would be byte-packed ASCII (42 prints "*", not
    /// "42"). A physical literal (`5 ns`) keeps its 64-bit folded value; the
    /// kernel recognizes it through the UNIT argument.
    pub(super) fn bind_textio_write_args(
        &self,
        args: &[Expr],
        arg_nodes: &[SyntaxNode],
        named: &NamedArgs,
    ) -> Vec<Expr> {
        const FORMALS: [&str; 5] = ["l", "value", "justified", "field", "unit"];
        let mut out: Vec<Option<Expr>> = vec![None; FORMALS.len()];
        for (i, a) in args.iter().enumerate() {
            let pos = named
                .get(i)
                .and_then(|n| n.as_ref())
                .and_then(|n| FORMALS.iter().position(|f| f.eq_ignore_ascii_case(n)))
                .unwrap_or(i);
            if pos < FORMALS.len() && out[pos].is_none() {
                out[pos] = Some(a.clone());
            }
        }
        if out[2].is_none() {
            out[2] = Some(Expr::Lit(Value::from_u64(32, 1)));
        }
        if out[3].is_none() {
            out[3] = Some(Expr::Lit(Value::from_u64(32, 0)));
        }
        if let (Some(v), Some(node)) = (out[1].take(), arg_nodes.get(1)) {
            out[1] = Some(if Self::is_bare_int_literal(node) {
                Expr::ToString {
                    e: Box::new(v),
                    boolean: false,
                    enum_lits: Vec::new(),
                }
            } else {
                v
            });
        }
        let mut res: Vec<Expr> = Vec::new();
        for slot in out.into_iter() {
            match slot {
                Some(e) => res.push(e),
                None => break,
            }
        }
        res
    }

    /// A `Literal` node holding exactly one integer literal and no unit
    /// ident (`42`, not `5 ns` and not `"str"`).
    fn is_bare_int_literal(n: &SyntaxNode) -> bool {
        if n.kind() != SyntaxKind::Literal {
            return false;
        }
        let c = real_children(n);
        c.len() == 1 && c[0].kind() == SyntaxKind::IntLiteral
    }
}
