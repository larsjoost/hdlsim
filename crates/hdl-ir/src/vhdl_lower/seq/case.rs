//! Case-statement lowering: choice expressions including range choices.

use super::*;

impl<'a> Lower<'a> {
    pub(super) fn lower_case(&mut self, s: &SyntaxNode) -> Stmt {
        let kids = real_children(s);
        let matching = kids.iter().any(|k| k.kind() == SyntaxKind::Matching);
        let expr = kids.iter().find(|k| is_expr_node(k.kind()));
        let expr = expr
            .map(|k| self.lower_expr(k, &self.consts.clone()))
            .unwrap_or_else(|| Expr::Lit(Value::x(1)));
        let mut items: Vec<(Vec<Expr>, Stmt)> = Vec::new();
        let mut default = None;
        for item in kids.iter().filter(|k| k.kind() == SyntaxKind::CaseItem) {
            let ik = real_children(item);
            let is_others = ik.iter().any(|k| k.kind() == SyntaxKind::Others);
            let conds = self.case_item_conds(&ik);
            let body = self.lower_seq_block(item);
            if is_others {
                default = Some(Box::new(body));
            } else {
                items.push((conds, body));
            }
        }
        Stmt::Case {
            expr,
            items,
            default,
            matching,
        }
    }

    /// Choice expressions of one case item: plain expressions and range
    /// choices (`lo to hi` / `lo downto hi`, flat children) as `$case_range`.
    fn case_item_conds(&mut self, ik: &[SyntaxNode]) -> Vec<Expr> {
        let mut conds = Vec::new();
        let mut i = 0;
        while i < ik.len() {
            let k = &ik[i];
            if i + 2 < ik.len()
                && is_expr_node(k.kind())
                && (self.kw(&ik[i + 1]) == "to" || self.kw(&ik[i + 1]) == "downto")
                && is_expr_node(ik[i + 2].kind())
            {
                let asc = self.kw(&ik[i + 1]) == "to";
                conds.push(Expr::Call {
                    name: crate::internal_names::FUNC_CASE_RANGE.into(),
                    args: vec![
                        self.lower_expr(k, &self.consts.clone()),
                        self.lower_expr(&ik[i + 2], &self.consts.clone()),
                        Expr::Lit(Value::from_u64(32, asc as u64)),
                    ],
                    shapes: Vec::new(),
                });
                i += 3;
            } else if is_expr_node(k.kind()) && k.kind() != SyntaxKind::Others {
                conds.push(self.lower_expr(k, &self.consts.clone()));
                i += 1;
            } else {
                i += 1;
            }
        }
        conds
    }
}
