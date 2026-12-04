//! # hdl-syntax
//!
//! Reusable lexing, parsing, and syntax trees for Verilog and VHDL.
//!
//! Pipeline position: first stage. Everything downstream (library manager,
//! elaboration, simulator, wave display) consumes the trees produced here. This
//! crate is deliberately independent of the simulator so other applications
//! (linters, formatters, LSP servers, doc generators) can depend on it alone.
//!
//! # Layout
//! - [`source`]: multi-file source database and byte spans.
//! - [`diagnostic`]: error/warning values with stable codes; never panics.
//! - [`token`]: token kinds shared by the lexers.
//! - [`cst`]: lossless concrete syntax tree (hand-rolled rowan-style green/red).
//! - [`language`]: the `Language` enum and the `LanguageFrontend` registry seam.
//! - [`verilog`], [`vhdl`]: per-language lexer, parser, and typed AST.
//!
//! # Invariants
//! - Lexing and parsing never panic on arbitrary input; failures are diagnostics.
//! - Every tree node carries a byte range into a [`source::SourceFile`].
//! - Output is deterministic: equal inputs produce equal trees and diagnostics.

pub mod cst;
pub mod diagnostic;
pub mod fmt;
pub mod kinds;
pub mod language;
pub mod lint;
pub mod source;
pub mod token;
pub mod verilog;
pub mod vhdl;

/// `.expect()` for internal invariants: on `None`, panics with the invariant
/// message prefixed by the call-site `file:line:`, so a release build
/// (`panic = "abort"`) still names the violated invariant and where.
/// For `Result` receivers, pass `$expr.ok()` (the invariant text should say
/// why the error cannot happen).
#[macro_export]
macro_rules! expect_invariant {
    ($expr:expr, $msg:literal $(,)?) => {
        match $expr {
            ::core::option::Option::Some(v) => v,
            ::core::option::Option::None => ::core::panic!(
                "invariant violated at {}:{}: {}",
                ::core::file!(),
                ::core::line!(),
                $msg
            ),
        }
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn expect_invariant_passes_values_through() {
        assert_eq!(expect_invariant!(Some(41), "never"), 41);
    }

    #[test]
    #[should_panic(expected = "invariant violated at")]
    fn expect_invariant_names_the_call_site() {
        let _ = expect_invariant!(None::<u8>, "the invariant text");
    }
}
