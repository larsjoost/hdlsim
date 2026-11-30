//! User-defined primitive (UDP) grammar (IEEE 1364-2005 ch. 9):
//! `primitive name ( ports ) ; port-decls [initial] table entries endtable endprimitive`.
//!
//! CST shape (lowerer reads it positionally):
//! `Udp { Name(udp), Name(port)*, Decl(port decls / initial), table tokens... }`
//! — the table body is kept as raw symbol tokens (`0 1 x z ? b -`, edges
//! `(01)`, `:` separators, `;` terminators) between the `table` keyword and
//! `endtable`; the lowerer splits entries on the puncts.
//!
//! Child module of `verilog::parser` (house pattern: grammar slices live in
//! child modules to keep the parser file at its standards baseline).

use crate::kinds::SyntaxKind;
use crate::token::TokenKind;

impl super::Parser<'_> {
    /// `primitive udp_name ( output_port [, input_port ...] ) ;` then the
    /// port declarations, optional `initial`, and the `table` body.
    pub(super) fn parse_udp(&mut self) {
        self.builder.start_node(SyntaxKind::Udp);
        self.bump(); // `primitive`
        let name = self.peek_text().to_string();
        self.bump_name_node(); // udp name
                               // Register so a later instantiation dispatches to the gate-shaped
                               // primitive instantiation grammar (unnamed/multi-instance forms).
        self.user_types.insert(name);
        self.expect_punct('(', "after the udp name");
        loop {
            if self.peek().kind == TokenKind::Ident {
                self.bump_name_node();
            } else {
                self.error_here("expected a udp port name");
                break;
            }
            if !self.eat_punct(',') {
                break;
            }
        }
        self.expect_punct(')', "to close the udp port list");
        self.expect_punct(';', "after the udp port list");
        // Port declarations and optional initial value, up to `table`.
        while !self.at_kw("table") && self.peek().kind != TokenKind::Eof {
            self.parse_udp_port_decl();
        }
        self.bump(); // `table`
                     // Table entries as raw tokens until `endtable`.
        while !self.at_kw("endtable") && self.peek().kind != TokenKind::Eof {
            self.bump();
        }
        self.eat_kw("endtable");
        self.eat_kw("endprimitive");
        // Optional trailing name, only when followed by `;` so the next
        // design unit (`endprimitive\nmodule m;`) is not eaten.
        if self.peek().kind == TokenKind::Ident
            && self.peek2().kind == TokenKind::Punct
            && self.peek2_text() == ";"
        {
            self.bump();
        }
        self.builder.finish_node();
    }

    /// One UDP port declaration: `output o;` / `input a, b;` / `reg q;` /
    /// `initial q = value;` — emitted as a `Decl` node.
    fn parse_udp_port_decl(&mut self) {
        self.builder.start_node(SyntaxKind::Decl);
        let kw = self.peek_text().to_string();
        self.bump(); // output | input | reg | initial
        match kw.as_str() {
            "output" | "reg" => {
                if self.peek().kind == TokenKind::Ident {
                    self.bump_name_node();
                }
                self.expect_punct(';', "after the udp declaration");
            }
            "input" => {
                loop {
                    if self.peek().kind == TokenKind::Ident {
                        self.bump_name_node();
                    } else {
                        self.error_here("expected an input port name");
                        break;
                    }
                    if !self.eat_punct(',') {
                        break;
                    }
                }
                self.expect_punct(';', "after the input declaration");
            }
            "initial" => {
                if self.peek().kind == TokenKind::Ident {
                    self.bump_name_node();
                }
                if self.eat_punct('=') {
                    self.parse_expression();
                }
                self.expect_punct(';', "after the initial value");
            }
            _ => {
                self.error_here("expected output/input/reg/initial in a udp");
                self.bump();
            }
        }
        self.builder.finish_node();
    }
}
