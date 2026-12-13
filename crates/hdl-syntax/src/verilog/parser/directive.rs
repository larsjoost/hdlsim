//! Compiler directives surviving preprocessing: `` `timescale `` argument
//! collection and macro-invocation line skipping. Child module of
//! `verilog::parser` (house pattern: cohesive grammar slices live in child
//! modules to keep the parser file at its standards baseline).

use crate::token::TokenKind;

impl super::Parser<'_> {
    /// Compiler directives surviving preprocessing (e.g. `timescale).
    pub(super) fn parse_directive(&mut self) {
        let d = self.bump(); // `name
        let name = self.src.text()[d.span.start as usize + 1..d.span.end as usize].to_string();
        if name == "timescale" {
            let line = self.src.line_col(d.span.start).0;
            let mut parts = String::new();
            while self.peek().kind != TokenKind::Eof
                && self.src.line_col(self.peek().span.start).0 == line
            {
                let t = self.bump();
                if !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment) {
                    parts.push_str(&self.src.text()[t.span.start as usize..t.span.end as usize]);
                    parts.push(' ');
                }
            }
            self.timescale = Some(parts.trim().to_string());
        } else {
            // A macro invocation: skip a balanced `(...)` arg list, then the line.
            if self.at_punct('(') {
                let mut depth = 0;
                while self.peek().kind != TokenKind::Eof {
                    if self.at_punct('(') {
                        depth += 1;
                        self.bump();
                    } else if self.at_punct(')') {
                        depth -= 1;
                        self.bump();
                        if depth == 0 {
                            break;
                        }
                    } else {
                        self.bump();
                    }
                }
            }
            // Skip the rest of the line.
            let line = self.src.line_col(d.span.start).0;
            while self.peek().kind != TokenKind::Eof
                && self.src.line_col(self.peek().span.start).0 == line
            {
                self.bump();
            }
        }
    }
}
