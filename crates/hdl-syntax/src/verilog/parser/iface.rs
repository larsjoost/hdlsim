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

    /// `modport name ( ports ) [, name ( ports )]* ;` — SystemVerilog
    /// interface modports (IEEE 1800-2017 25.5.4). The port group is a
    /// comma list whose items are bare member names or a direction
    /// prefixing a list of member names (`output a, b, c` — the direction
    /// holds until the next direction or the closing paren). Modports are
    /// access annotations; lowering keeps the unqualified members.
    pub(super) fn parse_modport_decl(&mut self) {
        self.builder.start_node(SyntaxKind::Modport);
        self.bump(); // `modport`
        loop {
            if self.peek().kind == TokenKind::Ident {
                self.bump_name_node();
            } else {
                self.error_here("expected a modport name");
                break;
            }
            if self.eat_punct('(') {
                while !self.at_punct(')') && self.peek().kind != TokenKind::Eof {
                    if self.at_kw("input")
                        || self.at_kw("output")
                        || self.at_kw("inout")
                        || self.at_kw("ref")
                    {
                        self.bump();
                    }
                    if self.peek().kind == TokenKind::Ident {
                        self.bump_name_node();
                    } else {
                        self.error_here("expected a member name in the modport group");
                        if self.at_punct(')') {
                            break;
                        }
                        self.bump();
                    }
                    if !self.eat_punct(',') {
                        break;
                    }
                }
                self.expect_punct(')', "to close the modport group");
            } else {
                self.error_here("expected `(` after the modport name");
            }
            if !self.eat_punct(',') {
                break;
            }
        }
        self.expect_punct(';', "to end the modport declaration");
        self.builder.finish_node();
    }
}
