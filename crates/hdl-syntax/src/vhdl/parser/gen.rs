//! Generate statements: `for`/`if`/`case` generate (incl. VHDL-2019 branch
//! labels and terminators, labeled case alternatives, bare-block bodies),
//! and the shared generate declarative part.
//!
//! Child module of `vhdl::parser`, the same pattern as `conc.rs`.

use crate::cst::Mark;
use crate::kinds::SyntaxKind;
use crate::token::TokenKind;

impl super::Parser<'_> {
    /// VHDL-2008 bare block as a generate-alternative body:
    /// `begin concurrent-stmts end [label] ;` (checked before the
    /// two-idents instantiation heuristic: `begin q <= ...`).
    pub(super) fn parse_bare_block(&mut self, label_mark: Option<Mark>) {
        match label_mark {
            Some(m) => self.builder.start_node_at(m, SyntaxKind::Block),
            None => self.start(SyntaxKind::Block),
        }
        self.bump(); // begin
        while !self.at_kw("end") && self.peek().kind != TokenKind::Eof {
            self.parse_concurrent_stmt();
        }
        self.expect_kw("end", "to close the block");
        if self.peek().kind == TokenKind::Ident {
            self.bump(); // optional label
        }
        self.expect_punct(';', "to end the block");
        self.builder.finish_node();
    }

    /// `[label :] case expr is when choices => concurrent-stmts ... end generate;`
    pub(super) fn parse_gen_case(&mut self) {
        self.start(SyntaxKind::GenCase);
        self.bump(); // case
        self.parse_expression();
        self.eat_kw("is"); // tolerated though not standard
        self.expect_kw("generate", "after the case-generate expression");
        while !self.at_kw("end") && self.peek().kind != TokenKind::Eof {
            self.parse_gen_case_item();
        }
        self.expect_kw("end", "to close the case-generate");
        self.eat_kw("case"); // `end case generate;` / `end generate;`
        self.eat_kw("generate");
        if self.peek().kind == TokenKind::Ident {
            self.bump(); // optional label
        }
        self.expect_punct(';', "to end the case-generate");
        self.builder.finish_node();
    }

    /// One case-generate alternative: `when [lbl :] choices => body`. The
    /// body is a bare block (`begin ... end lbl;`) for labeled alternatives,
    /// otherwise declarations plus concurrent statements.
    pub(super) fn parse_gen_case_item(&mut self) {
        self.expect_kw("when", "before a case-generate alternative");
        self.start(SyntaxKind::CaseItem);
        self.parse_gen_case_choices();
        if self.peek_op2().as_deref() == Some("=>") {
            self.bump();
            self.bump();
        } else {
            self.error_here("expected '=>' in a case-generate alternative");
        }
        // A `begin` directly after `=>` starts either a bare block body
        // (`begin ... end [label];`) or the generate body (`begin ... end
        // generate;`) — disambiguated by what follows the matching `end`.
        if self.at_kw("begin") && self.gen_case_begin_is_bare_block() {
            self.parse_bare_block(None);
        } else {
            self.parse_gen_decl_part();
            while !self.at_kw("when") && !self.at_kw("end") && self.peek().kind != TokenKind::Eof {
                self.parse_concurrent_stmt();
            }
        }
        self.builder.finish_node();
    }

    /// Whether a `begin` directly after `when choices =>` opens a bare block
    /// (`begin stmts end [label];`) rather than the generate body (`begin
    /// stmts end generate;`): the token after `begin` must not be `when`
    /// (that would start the next alternative), and the token after the
    /// matching `end` must not be `generate`/`case`.
    fn gen_case_begin_is_bare_block(&self) -> bool {
        if self.peek2_text().eq_ignore_ascii_case("when") {
            return false;
        }
        let mut depth = 0i32;
        let mut i = self.skip_trivia_from(self.pos);
        while i < self.tokens.len() {
            let t = &self.tokens[i];
            if matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment) {
                i += 1;
                continue;
            }
            let text = &self.src.text()[t.span.start as usize..t.span.end as usize];
            match text.to_ascii_lowercase().as_str() {
                "begin" | "process" | "block" | "if" | "for" | "case" | "loop" => depth += 1,
                "end" => {
                    depth -= 1;
                    if depth == 0 {
                        let j = self.skip_trivia_from(i + 1);
                        let after = &self.tokens[j.min(self.tokens.len() - 1)];
                        let a =
                            &self.src.text()[after.span.start as usize..after.span.end as usize];
                        return !matches!(a.to_ascii_lowercase().as_str(), "generate" | "case");
                    }
                }
                _ => {}
            }
            i += 1;
        }
        false
    }

    /// The choices of a case-generate alternative: an optional VHDL-2008/2019
    /// label (`when lbl : ...`, also before `others`), then `others` or a
    /// choice list.
    pub(super) fn parse_gen_case_choices(&mut self) {
        // Alternative label: `when lbl : choice =>` / `when lbl : others =>`.
        if self.peek().kind == TokenKind::Ident
            && self.peek2_text() == ":"
            && self.peek3_text() != "="
        {
            self.bump();
            self.bump();
        }
        if self.at_kw("others") {
            self.start(SyntaxKind::Others);
            self.bump();
            self.builder.finish_node();
            return;
        }
        loop {
            self.parse_expression();
            if self.eat_punct('|') {
                continue;
            }
            if !self.eat_punct(',') {
                break;
            }
        }
    }

    /// True when the next token starts a declarative item (as opposed to a
    /// concurrent statement) inside a generate body. `for` is excluded: it
    /// would be ambiguous with a nested for-generate.
    pub(super) fn at_decl_start(&self) -> bool {
        if self.peek().kind != TokenKind::Ident {
            return false;
        }
        matches!(
            self.peek_text().to_ascii_lowercase().as_str(),
            "signal"
                | "constant"
                | "variable"
                | "type"
                | "subtype"
                | "component"
                | "function"
                | "procedure"
                | "shared"
                | "alias"
                | "attribute"
                | "file"
                | "use"
                | "package"
        )
    }

    /// Declarative part of a generate body: declarations up to an optional
    /// `begin` keyword (required by VHDL only when declarations are present).
    pub(super) fn parse_gen_decl_part(&mut self) {
        while self.at_decl_start() && self.peek().kind != TokenKind::Eof {
            self.parse_decl();
        }
        self.eat_kw("begin");
    }

    /// `[label :] for var in range generate [decls begin] concurrent-stmts end generate [label] ;`
    pub(super) fn parse_gen_for(&mut self) {
        self.start(SyntaxKind::GenFor);
        self.bump(); // for
        if self.peek().kind == TokenKind::Ident {
            self.parse_name();
        }
        self.expect_kw("in", "in for-generate");
        // Discrete range: `expr to/downto expr`, `name'range`, or a subtype
        // indication (`integer range 0 to 3`). Kept inline (no Range node) —
        // the lowerer reads the bound expressions directly.
        if self.at_kw("range") {
            self.bump();
            if self.at_punct('<') {
                self.bump();
                self.bump(); // range <>
            } else {
                self.parse_expression();
                if self.at_kw("to") || self.at_kw("downto") {
                    self.bump();
                    self.parse_expression();
                }
            }
        } else {
            self.parse_expression();
            if self.at_kw("range") {
                // Subtype indication with a range constraint.
                self.bump();
                if self.at_punct('<') {
                    self.bump();
                    self.bump(); // <>
                } else {
                    self.parse_expression();
                    if self.at_kw("to") || self.at_kw("downto") {
                        self.bump();
                        self.parse_expression();
                    }
                }
            } else if self.at_kw("to") || self.at_kw("downto") {
                self.bump();
                self.parse_expression();
            }
        }
        self.expect_kw("generate", "in for-generate");
        self.parse_gen_decl_part();
        while !self.at_kw("end") && self.peek().kind != TokenKind::Eof {
            self.parse_concurrent_stmt();
        }
        self.expect_kw("end", "to close for-generate");
        self.eat_kw("for"); // `end for generate;` / `end generate;`
        self.eat_kw("generate");
        if self.peek().kind == TokenKind::Ident {
            self.bump(); // optional label
        }
        self.expect_punct(';', "to end for-generate");
        self.builder.finish_node();
    }

    /// VHDL-2019 optional label between `if`/`elsif`/`else` and the condition:
    /// `if label_a : true generate`.
    fn eat_gen_branch_label(&mut self) {
        if self.peek().kind == TokenKind::Ident
            && self.peek2_text() == ":"
            && self.peek3_text() != "="
        {
            self.bump();
            self.bump();
        }
    }

    /// VHDL-2019 branch terminator `end branch_label;` before the final
    /// `end generate;` (not `end generate;`/`end case;` itself). Returns
    /// true when one was consumed.
    fn eat_gen_branch_end_label(&mut self) -> bool {
        if self.at_kw("end")
            && self.peek2().kind == TokenKind::Ident
            && self.peek3_text() == ";"
            && !matches!(
                self.peek2_text().to_ascii_lowercase().as_str(),
                "generate" | "case" | "if"
            )
        {
            self.bump(); // end
            self.bump(); // branch label
            self.bump(); // ;
            return true;
        }
        false
    }

    /// `[label :] if [label :] cond generate stmts [elsif [label :] cond generate stmts]* [else [label :] generate stmts] end generate [label] ;`
    pub(super) fn parse_gen_if(&mut self) {
        self.start(SyntaxKind::GenIf);
        self.bump(); // if
        self.eat_gen_branch_label();
        self.parse_expression();
        self.expect_kw("generate", "in if-generate");
        loop {
            self.parse_gen_decl_part();
            while !self.at_kw("end")
                && !self.at_kw("elsif")
                && !self.at_kw("else")
                && self.peek().kind != TokenKind::Eof
            {
                self.parse_concurrent_stmt();
            }
            if self.at_kw("elsif") {
                self.bump();
                self.eat_gen_branch_label();
                self.parse_expression();
                self.expect_kw("generate", "in elsif-generate");
                continue;
            }
            if self.at_kw("else") {
                self.bump();
                self.eat_gen_branch_label();
                self.expect_kw("generate", "in else-generate");
                self.parse_gen_decl_part();
                while !self.at_kw("end") && self.peek().kind != TokenKind::Eof {
                    self.parse_concurrent_stmt();
                }
            }
            if self.eat_gen_branch_end_label() {
                continue;
            }
            break;
        }
        self.expect_kw("end", "to close if-generate");
        self.eat_kw("if"); // `end if generate;` / `end generate;`
        self.eat_kw("generate");
        if self.peek().kind == TokenKind::Ident {
            self.bump(); // optional label
        }
        self.expect_punct(';', "to end if-generate");
        self.builder.finish_node();
    }
}
