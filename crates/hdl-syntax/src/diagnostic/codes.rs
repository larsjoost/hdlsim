//! Diagnostic code registry: the known-code table, code interning, and the
//! `hdlsim explain` explanations.

/// Known diagnostic codes (interned as `&'static str` on decode; unknown codes
/// from a corrupt cache collapse to "E0000").
const KNOWN_CODES: &[&str] = &[
    "E0001", "E0002", "E0101", "E0102", "E0103", "E0104", "E0105", "E0106", "E0201", "E0202",
    "E0301", "E0401", "E0501", "W0001", "W0401", "W0601", "W0701", "W0702",
];

pub(super) fn intern_code(s: &str) -> &'static str {
    KNOWN_CODES
        .iter()
        .find(|c| **c == s)
        .copied()
        .unwrap_or("E0000")
}

/// Explanations for every code in [`KNOWN_CODES`] plus the lint codes emitted
/// by [`crate::lint`]. Backs `hdlsim explain <code>`.
const CODE_EXPLAIN: &[(&str, &str)] = &[
    ("E0000", "placeholder substituted for an unrecognized code (e.g. from a corrupt cache entry); re-run with --no-cache to see the real code"),
    ("E0001", "generic error (reserved)"),
    ("E0002", "generic error (reserved)"),
    ("E0101", "lexer: unexpected character (a non-ASCII byte in Verilog sources; VHDL uses this code for other invalid characters)"),
    ("E0102", "unterminated block comment; add `*/` to close it"),
    ("E0103", "unterminated string literal; add a closing quote"),
    ("E0104", "`$` must be followed by a system task name (e.g. $display, $finish)"),
    ("E0105", "backtick must be followed by a compiler directive name (e.g. `define, `include)"),
    ("E0106", "expected a base specifier after `'` in a based literal (valid bases: 'b 'o 'd 'h, optionally signed: 'sb ...)"),
    ("E0201", "cannot read a `include file (I/O error); check the path and permissions, and add its directory with -I"),
    ("E0202", "`include file not found; searched the include dirs (-I) and the including file's directory"),
    ("E0301", "parser: a token was expected here (commonly `;`); the message names the exact expected token"),
    ("E0401", "lowering/semantic error, e.g. unknown identifier or port without a name; see the message"),
    ("E0501", "library manager file I/O error: a source file could not be read; check the path and permissions"),
    ("W0001", "lint: trailing whitespace (auto-fixable with hdlsim lint --fix)"),
    ("W0002", "lint: tab character; use spaces instead (auto-fixable with hdlsim lint --fix)"),
    ("W0003", "lint: line longer than 100 columns"),
    ("W0101", "lint: case statement without a default arm"),
    ("W0102", "lint: blocking '=' assignment inside an edge-triggered always block; use '<='"),
    ("W0201", "lint: VHDL null statement does nothing"),
    ("W0401", "VHDL lowering warning, e.g. an unsupported construct degraded to a no-op; see the message"),
    ("W0501", "analyze: signal is never driven anywhere in its module, so it stays X; check for a missing assignment or port connection"),
    ("W0502", "analyze: signal is never read (dead logic); remove it or wire it to an output/port"),
    ("W0601", "deps: design unit referenced by an instantiation was not found in any library, so the file list omits its sources; index the project (hdlsim init), add -L name=path, or generate the missing IP output products"),
    ("W0701", "library manager: unresolved library unit in a `use` clause; add the missing source file or library mapping (`-L name=path`)"),
    ("W0702", "library manager: design unit found by project search rather than a configured library; run `hdlsim init` or add `-L name=path` so it is indexed directly"),
];

/// Explain a diagnostic or lint code (`hdlsim explain E0301`). Covers every
/// code in [`KNOWN_CODES`] plus the lint codes from [`crate::lint`].
pub fn explain_code(code: &str) -> Option<&'static str> {
    CODE_EXPLAIN
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, e)| *e)
}

/// All explainable codes with their texts, in table order.
pub fn explained_codes() -> impl Iterator<Item = (&'static str, &'static str)> {
    CODE_EXPLAIN.iter().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_code_has_an_explanation() {
        for c in KNOWN_CODES {
            assert!(explain_code(c).is_some(), "no explanation for {}", c);
        }
        // Lint/analyze codes live outside KNOWN_CODES, but are explainable too.
        for c in [
            "W0002", "W0003", "W0101", "W0102", "W0201", "W0501", "W0502",
        ] {
            assert!(explain_code(c).is_some(), "no explanation for {}", c);
        }
        assert!(explain_code("E0301").unwrap().contains("expected"));
        assert!(explain_code("X9999").is_none());
        assert_eq!(explained_codes().count(), CODE_EXPLAIN.len());
    }
}
