//! SystemVerilog `interface ... endinterface` design units: the ANSI
//! interface header (name, imports, `#(params)`, port list) and the body
//! items, parsed with the same shapes as a module. Child module of
//! `verilog::parser` (house pattern: cohesive grammar slices live in child
//! modules to keep the parser file at its standards baseline).

use crate::kinds::SyntaxKind;
use crate::token::TokenKind;

impl super::Parser<'_> {
    /// `interface [name] [import ...] [#(params)] [(ports)] ;
    /// items endinterface` — same header and item shapes as a module.
    pub(super) fn parse_interface(&mut self) {
        self.builder.start_node(SyntaxKind::Interface);
        self.bump(); // `interface`
        if self.peek().kind == TokenKind::Ident {
            self.bump_name_node();
        } else {
            self.error_here("expected interface name");
        }
        while self.at_kw("import") {
            self.parse_import(false);
        }
        if self.at_punct('#') {
            self.parse_header_params();
        }
        if self.eat_punct('(') {
            self.parse_port_list();
            self.expect_punct(')', "to close the port list");
        }
        self.expect_punct(';', "after the interface header");
        while !self.at_kw("endinterface") && self.peek().kind != TokenKind::Eof {
            self.parse_module_item();
        }
        if self.eat_kw("endinterface") {
            if self.eat_punct(':') && self.peek().kind == TokenKind::Ident {
                self.bump();
            }
        } else {
            self.error_here("expected `endinterface`");
        }
        self.builder.finish_node();
    }
}
