//! Verilog instantiation grammar: module instantiations (with `#(...)`
//! parameter overrides and named/`.*`/positional port connections) and gate
//! primitive instantiations (with drive strengths). Child module of
//! `verilog::parser` (house pattern: cohesive grammar slices live in child
//! modules to keep the parser file at its standards baseline).

use crate::kinds::SyntaxKind;
use crate::token::TokenKind;

impl super::Parser<'_> {
    /// `modname [#(...)] inst [range] (, ...) (port conns);`.
    pub(super) fn parse_instantiation(&mut self) {
        self.builder.start_node(SyntaxKind::Inst);
        // bump_name_node flushes leading trivia first — a comment directly
        // above must not join the module name, which is the design-unit name
        // resolved at elaboration.
        self.bump_name_node();
        // Optional parameter override `#(...)` — structured as ParamAssign nodes.
        if self.at_punct('#') {
            self.parse_inst_param_overrides();
        }
        // Instance name(s).
        loop {
            if self.peek().kind == TokenKind::Ident {
                self.bump_name_node();
            } else {
                self.error_here("expected instance name");
                break;
            }
            self.parse_optional_range();
            if !self.eat_punct(',') {
                break;
            }
        }
        self.expect_punct('(', "before the port connections");
        self.parse_port_conn_list();
        self.expect_punct(')', "to close the port connections");
        self.expect_punct(';', "to end the instantiation");
        self.builder.finish_node();
    }

    /// `#( .P(expr), expr, ... )` — one ParamAssign per override, named
    /// (`.name(expr)`) or positional.
    fn parse_inst_param_overrides(&mut self) {
        self.bump(); // #
        self.expect_punct('(', "after `#`");
        while !self.at_punct(')') && self.peek().kind != TokenKind::Eof {
            self.builder.start_node(SyntaxKind::ParamAssign);
            if self.eat_punct('.') {
                if self.peek().kind == TokenKind::Ident {
                    self.builder.start_node(SyntaxKind::Name);
                    self.bump();
                    self.builder.finish_node();
                }
                self.expect_punct('(', "after the parameter name");
                if !self.at_punct(')') {
                    self.parse_expression();
                }
                self.expect_punct(')', "to close the parameter override");
            } else {
                // Positional override.
                self.parse_expression();
            }
            self.builder.finish_node();
            if !self.eat_punct(',') {
                break;
            }
        }
        self.expect_punct(')', "to close the parameter override list");
    }

    /// Port connections between already-consumed parentheses: named
    /// `.port(expr)` / `.*`, or positional expressions, comma-separated.
    fn parse_port_conn_list(&mut self) {
        loop {
            if self.at_punct(')') || self.peek().kind == TokenKind::Eof {
                break;
            }
            self.parse_port_conn();
            if !self.eat_punct(',') {
                break;
            }
        }
    }

    fn parse_port_conn(&mut self) {
        self.builder.start_node(SyntaxKind::PortConn);
        if self.eat_punct('.') {
            if self.eat_punct('*') {
                // `.*`: unconnected ports bind to same-named signals; elab resolves.
                self.builder.finish_node();
                return;
            }
            self.parse_conn_name_and_value("to close the port connection");
        } else {
            // Positional connection.
            self.parse_expression();
        }
        self.builder.finish_node();
    }

    /// After the leading `.`, parse `name` with an optional `(expr)` — shared
    /// by port connections and named call arguments (same CST shape).
    pub(super) fn parse_conn_name_and_value(&mut self, close_msg: &str) {
        if self.peek().kind == TokenKind::Ident {
            self.builder.start_node(SyntaxKind::Name);
            self.bump();
            self.builder.finish_node();
        }
        if self.eat_punct('(') {
            if !self.at_punct(')') {
                self.parse_expression();
            }
            self.expect_punct(')', close_msg);
        }
    }

    /// Gate primitive instantiation (IEEE 1364-2005 §7.4):
    /// `gate [strength] [name [range]] (terminals) {, [name [range]] (terminals)} ;`
    /// — the instance name is optional and every instance carries its own
    /// terminal list. One `Inst` node holds the gate keyword as its first
    /// `Name` child; the `(...)` groups stay delimited by their punct
    /// children, so the lowerer splits instances on the parens.
    pub(super) fn parse_gate_inst(&mut self) {
        self.builder.start_node(SyntaxKind::Inst);
        // bump_name_node flushes leading trivia first — a comment directly
        // above must not join the gate keyword, which the lowerer matches.
        self.bump_name_node(); // gate keyword
        if self.at_punct('(') && self.peek2().kind == TokenKind::Ident && self.is_strength(1) {
            self.bump();
            loop {
                self.bump();
                if !self.eat_punct(',') {
                    break;
                }
            }
            self.expect_punct(')', "to close the strength list");
        }
        // Optional rise/fall delay shared by all instances: `and #5 g(o, a);`.
        if self.at_punct('#') {
            self.builder.start_node(SyntaxKind::Delay);
            self.bump();
            self.parse_delay_value("to close the gate delay");
            self.builder.finish_node();
        }
        loop {
            // Optional instance name and range: `nand g1 [3:0] (n, a, b);`
            if self.peek().kind == TokenKind::Ident {
                self.bump_name_node();
                self.parse_optional_range();
            }
            self.expect_punct('(', "before the gate ports");
            self.parse_port_conn_list();
            self.expect_punct(')', "to close the gate ports");
            if !self.eat_punct(',') {
                break;
            }
        }
        self.expect_punct(';', "to end the gate instantiation");
        self.builder.finish_node();
    }
}
