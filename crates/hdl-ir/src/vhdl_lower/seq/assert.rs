//! Assert/report statement lowering: the shared `assert`/`report` SysCall
//! shape and the severity resolution. Split out of `seq.rs` to keep the
//! module under its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Lower an assert/report statement: covers both `assert cond [report
    /// msg] [severity lvl]` and `report msg [severity lvl]` (the parser
    /// uses one node kind).
    pub(super) fn lower_assert_stmt(&mut self, s: &SyntaxNode) -> Stmt {
        let kids = real_children(s);
        let first_kw = kids
            .iter()
            .find(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .unwrap_or_default();
        let severity = self.assert_severity(&kids, &first_kw);
        // The report/assert message is type string (LRM 10.2/10.5), so a
        // string literal in it (`report tag & "-";`) is ASCII text, not a
        // 1-bit metalue vector. This stays narrower than `str_ctx`: nested
        // call arguments (`boolean'image(unk = '1')`) keep their scalar
        // semantics, and the condition keeps the plain context entirely —
        // `if slv = "0001"` compares 1-bit-per-character vectors.
        let mut after_report = false;
        let mut exprs: Vec<Expr> = Vec::new();
        for k in kids {
            if k.kind() == SyntaxKind::Ident {
                let kw = self.kw(&k);
                if kw == "report" {
                    after_report = true;
                } else if kw == "severity" {
                    after_report = false;
                }
            }
            if !is_expr_node(k.kind()) {
                continue;
            }
            let saved = self.report_ctx;
            if after_report {
                self.report_ctx = true;
            }
            exprs.push(self.lower_expr(&k, &self.consts.clone()));
            self.report_ctx = saved;
        }
        if !severity.is_empty() {
            exprs.push(Expr::Lit(string_value(&severity)));
        }
        Stmt::SysCall {
            name: if first_kw == "report" {
                "report"
            } else {
                "assert"
            }
            .to_string(),
            args: exprs,
            shapes: Vec::new(),
        }
    }

    /// Resolve an assert/report severity to its LRM name ("note" /
    /// "warning" / "error" / "failure") — empty when it cannot be known at
    /// lower time. A written keyword wins. A `severity C` named constant is
    /// const-folded: the parser keeps a non-keyword severity as a bare
    /// identifier (not an expression), enum constants carry their
    /// declaration-order position as the value (see types.rs), and
    /// severity_level is (note, warning, error, failure). Nothing written
    /// defaults per LRM 10.2 to error for assert (report's note default is
    /// applied by the kernel). A written non-constant (variable) severity
    /// stays empty rather than guessing a level.
    fn assert_severity(&self, kids: &[SyntaxNode], first_kw: &str) -> String {
        let keyword = kids
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k))
            .find(|w| matches!(w.as_str(), "note" | "warning" | "error" | "failure"));
        if let Some(w) = keyword {
            return w;
        }
        let written = kids
            .iter()
            .skip_while(|k| !(k.kind() == SyntaxKind::Ident && self.kw(k) == "severity"))
            .skip(1)
            .find(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.kw(k));
        let Some(name) = written else {
            return if first_kw == "report" {
                String::new()
            } else {
                "error".to_string()
            };
        };
        let folded = self
            .consts
            .get(&name)
            .to_owned()
            .and_then(|v| match v.to_u64() {
                Some(0) => Some("note".to_string()),
                Some(1) => Some("warning".to_string()),
                Some(2) => Some("error".to_string()),
                Some(3) => Some("failure".to_string()),
                _ => None,
            });
        folded.unwrap_or_default()
    }
}
