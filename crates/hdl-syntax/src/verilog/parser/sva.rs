//! SVA-lite concurrent property parsing: `assert|assume|cover property` and
//! the `|->` / `|=>` property operators. Child module of `verilog::parser`
//! (house pattern: cohesive grammar slices live in child modules to keep the
//! parser file at its standards baseline). Parsed but not simulated — the
//! lowerer turns assert-properties into checked always-processes.

use crate::kinds::SyntaxKind;
use crate::token::TokenKind;

impl super::Parser<'_> {
    /// `assert|assume|cover property (@(sens) prop);` module item (SVA-lite),
    /// or a reference to a named property: `assume property (p_name) else ...;`
    /// (the named form is an annotation — it is parsed and skipped, like the
    /// inline assume/cover).
    pub(super) fn parse_sva_property(&mut self, kw: &str) {
        let kind = match kw {
            "assert" => SyntaxKind::AssertProperty,
            "assume" => SyntaxKind::AssumeProperty,
            _ => SyntaxKind::CoverProperty,
        };
        self.builder.start_node(kind);
        self.bump(); // assert/assume/cover
        if !self.eat_kw("property") {
            self.error_here("expected `property`");
        }
        if !self.eat_punct('(') {
            self.error_here("expected `(` after `property`");
        }
        if self.eat_punct('@') {
            self.parse_sens_list();
            self.parse_property();
            self.expect_punct(')', "to close the property");
        } else if self.peek().kind == crate::token::TokenKind::Ident {
            // Named property instance: `assume property (p_reset_handshake)`.
            self.builder.start_node(SyntaxKind::Name);
            self.bump();
            self.builder.finish_node();
            self.expect_punct(')', "to close the property");
        } else {
            self.error_here("SVA-lite property needs a clocking event, e.g. `@(posedge clk)`");
        }
        // Action block (IEEE 1800-2017 16.10): `[stmt] else [stmt]` — a pass
        // action may appear with or without a following `else`; each action
        // statement consumes its own `;`.
        if self.eat_punct(';') {
            // No action block.
        } else if self.eat_kw("else") {
            self.parse_statement();
        } else {
            self.parse_statement();
            if self.eat_kw("else") {
                self.parse_statement();
            }
        }
        self.builder.finish_node();
    }

    /// Property expression: `expr`, `expr |-> expr`, or `expr |=> expr`,
    /// with an optional cycle delay (`##N` / `##[N:M]`) before the consequent
    /// and an optional repetition (`[*N]` / `[*N:M]` / `[*]`) after it.
    /// `|->` / `|=>` lex as the single-char puncts `|`, `-`/`=`, `>`, so the
    /// antecedent/consequent are parsed one precedence level above `|`.
    pub(super) fn parse_property(&mut self) {
        self.builder.start_node(SyntaxKind::Property);
        let mark = self.builder.mark();
        // A parenthesized nested property — `(a |-> b)` — opens a property,
        // not an expression: `|->`/`|=>` are not expression operators, so a
        // paren group containing an implication must be parsed recursively
        // (IEEE 1800-2017 16.4: property_expr ::= '(' property_expr ')').
        if self.at_punct('(') && self.paren_contains_imp() {
            self.builder.start_node_at(mark, SyntaxKind::ParenExpr);
            self.bump(); // (
            self.parse_property();
            self.expect_punct(')', "to close the parenthesized property");
            self.builder.finish_node();
        } else {
            self.parse_unary();
            self.parse_binops(mark, 7);
        }
        // Property tail (IEEE 1800-2017 16.7): after the antecedent operand
        // chain, an implication (`|->`/`|=>`) takes over; a top-level boolean
        // operator (`&&`/`||` — the property's boolean layer) continues the
        // chain, which is how an antecedent like `ena && enb` reaches its
        // `|->`. A remaining single-`|` chain (bitwise or) is consumed at the
        // end for plain boolean properties.
        loop {
            let is_imp = self.at_punct('|')
                && ((self.peek2_text() == "-" && self.peek3_text() == ">")
                    || (self.peek2_text() == "=" && self.peek3_text() == ">"));
            if is_imp {
                self.parse_implication();
                continue;
            }
            if self.peek_op2().is_some_and(|op| op == "&&" || op == "||") {
                self.parse_binops(mark, 4);
                continue;
            }
            break;
        }
        self.parse_binops(mark, 6);
        self.builder.finish_node();
    }

    /// After `|->`/`|=>` is consumed as a plain `|`/`-`/`=`/`>` punct run:
    /// the optional cycle delay (`##N` / `##[N:M]`), the consequent, and its
    /// optional sequence repetition (`[*N]` / `[*N:M]` / `[*]`).
    fn parse_implication(&mut self) {
        self.bump(); // |
        self.bump(); // - or =
        self.bump(); // >
                     // Cycle delay: `##N` or `##[N:M]` (N may be an expression).
        if self.at_punct('#') && self.peek2_text() == "#" {
            self.bump();
            self.bump();
            if self.eat_punct('[') {
                self.parse_expression();
                if self.eat_punct(':') {
                    self.parse_expression();
                }
                self.expect_punct(']', "to close the cycle-delay range");
            } else {
                self.parse_unary();
            }
        }
        let mark2 = self.builder.mark();
        self.parse_unary();
        // The consequent is itself a property_expr: its top-level boolean
        // layer (`&&`/`||`) binds tighter than nothing after the implication,
        // so it is consumed here (IEEE 1800-2017 16.7). `|->` inside is left
        // for a re-check by `parse_property`'s tail loop.
        self.parse_binops(mark2, 4);
        // Sequence repetition: `[*N]`, `[*N:M]`, `[*]`, `[+]`.
        if self.at_punct('[') && self.peek2_text() == "*" {
            self.bump();
            self.bump();
            if !self.at_punct(']') {
                self.parse_expression();
                if self.eat_punct(':') {
                    self.parse_expression();
                }
            }
            self.expect_punct(']', "to close the repetition range");
        }
    }

    /// Does the paren group starting at the current `(` hold an implication
    /// operator (`|->` / `|=>`) at its own level? Then the group is a nested
    /// property, which the plain expression grammar cannot parse. The scan
    /// tracks paren/bracket depth; a bare `| - >` sequence inside a group
    /// (`a | -b > c`) would misfire, which no legal property does.
    fn paren_contains_imp(&self) -> bool {
        // self.pos may sit on trivia before the `(` — anchor on the token
        // at_punct matched, then scan from the one after it.
        let open = self.skip_trivia_from(self.pos);
        let mut i = self.skip_trivia_from(open + 1);
        let mut depth = 0usize;
        while i < self.tokens.len() {
            let t = &self.tokens[i];
            i += 1;
            if t.kind != TokenKind::Punct {
                continue;
            }
            let text = &self.src.text()[t.span.start as usize..t.span.end as usize];
            match text {
                "(" | "[" => depth += 1,
                ")" => {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                }
                "]" => depth = depth.saturating_sub(1),
                "|" => {
                    let mut j = i;
                    let mut nxt = Vec::new();
                    while nxt.len() < 2 && j < self.tokens.len() {
                        let tk = &self.tokens[j];
                        if tk.kind == TokenKind::Punct {
                            nxt.push(
                                self.src.text()[tk.span.start as usize..tk.span.end as usize]
                                    .to_string(),
                            );
                        }
                        j += 1;
                    }
                    if nxt.len() >= 2 && nxt[0] == "-" && nxt[1] == ">"
                        || nxt.len() >= 2 && nxt[0] == "=" && nxt[1] == ">"
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// A named property declaration (IEEE 1800-2017 16.6):
    /// `property name [(ports)]; [@(clocking)] spec ; endproperty [: label]`.
    /// Parsed as an annotation item — the lowerer drops it; properties are
    /// referenced by name from `assert/assume/cover property (name)`, which
    /// are annotations too.
    pub(super) fn parse_property_decl(&mut self) {
        self.builder.start_node(SyntaxKind::PropertyDecl);
        self.bump(); // `property`
        if self.peek().kind == crate::token::TokenKind::Ident {
            self.bump_name_node();
        } else {
            self.error_here("expected property name");
        }
        // Optional formal port list: unsupported (raw-skipped), vendor
        // properties in scope are argument-free.
        if self.eat_punct('(') {
            while !self.at_punct(')') && self.peek().kind != crate::token::TokenKind::Eof {
                self.bump();
            }
            self.expect_punct(')', "to close the property port list");
        }
        self.expect_punct(';', "after the property header");
        if self.eat_punct('@') {
            self.parse_sens_list();
        }
        self.parse_property();
        self.expect_punct(';', "after the property spec");
        if self.eat_kw("endproperty") {
            if self.eat_punct(':') && self.peek().kind == crate::token::TokenKind::Ident {
                self.bump();
            }
        } else {
            self.error_here("expected `endproperty`");
        }
        self.builder.finish_node();
    }
}
