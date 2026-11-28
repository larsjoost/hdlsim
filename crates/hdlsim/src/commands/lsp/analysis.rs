//! Document analysis behind the LSP: lex+parse one editor buffer with the
//! same front-ends as `hdlsim check`, LSP position <-> byte-offset mapping
//! (0-based line, UTF-16 column), diagnostics conversion, hover text, and
//! go-to-definition lookup within the open document.

use crate::json::{Json, JsonCtor};
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::diagnostic::{Diagnostic, Severity};
use hdl_syntax::kinds::SyntaxKind;
use hdl_syntax::language::Language;
use hdl_syntax::source::{SourceDb, Span};
use std::path::PathBuf;

/// `file:///path/to/x.v` -> `/path/to/x.v`, with percent-decoding.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    Some(PathBuf::from(percent_decode(rest)))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = match std::str::from_utf8(&bytes[i + 1..i + 3]) {
                Ok(h) => h,
                Err(_) => {
                    out.push(bytes[i]);
                    i += 1;
                    continue;
                }
            };
            if let Ok(b) = u8::from_str_radix(hex, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Lex + parse one document (raw text, so spans align with the editor buffer).
pub(crate) fn parse_doc(path: &std::path::Path, text: &str) -> Vec<Diagnostic> {
    match parse_root(path, text) {
        Some((_db, _root, diags)) => diags,
        None => Vec::new(),
    }
}

/// Parse a document and return the db, CST root, and diagnostics.
pub(crate) fn parse_root(
    path: &std::path::Path,
    text: &str,
) -> Option<(SourceDb, SyntaxNode, Vec<Diagnostic>)> {
    let mut db = SourceDb::new();
    let id = db.add_file(path.display().to_string(), text).ok()?;
    let (root, diags) = match Language::from_path(path)? {
        Language::Verilog => {
            let p = hdl_syntax::verilog::parser::parse_file(id, db.file(id));
            (p.root, p.diags)
        }
        Language::Vhdl => {
            let p = hdl_syntax::vhdl::parser::parse_file(id, db.file(id));
            (p.root, p.diags)
        }
    };
    Some((db, root, diags))
}

/// LSP position: 0-based line, 0-based UTF-16 code-unit column.
pub fn offset_to_position(text: &str, offset: u32) -> (u32, u32) {
    let off = (offset as usize).min(text.len());
    let mut line = 0u32;
    let mut col = 0u32;
    for (i, ch) in text.char_indices() {
        if i >= off {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            col += ch.len_utf16() as u32;
        }
    }
    (line, col)
}

pub(crate) fn to_lsp_diag(text: &str, d: &Diagnostic) -> Json {
    let span: Option<Span> = d.span;
    let (s, e) = span.map(|sp| (sp.start, sp.end)).unwrap_or((0, 0));
    let (sl, sc) = offset_to_position(text, s);
    let (el, ec) = offset_to_position(text, e.max(s));
    let severity = match d.severity {
        Severity::Error => 1,
        Severity::Warning => 2,
        Severity::Note => 4,
    };
    Json::obj(vec![
        (
            "range",
            Json::obj(vec![
                (
                    "start",
                    Json::obj(vec![("line", Json::num(sl)), ("character", Json::num(sc))]),
                ),
                (
                    "end",
                    Json::obj(vec![("line", Json::num(el)), ("character", Json::num(ec))]),
                ),
            ]),
        ),
        ("severity", Json::num(severity)),
        ("code", Json::str(d.code)),
        ("source", Json::str("hdlsim")),
        ("message", Json::str(d.message.clone())),
    ])
}

/// LSP `Position` (0-based line, UTF-16 column) -> byte offset. Inverse of
/// [`offset_to_position`].
pub fn position_to_offset(text: &str, line: u32, character: u32) -> Option<u32> {
    let mut cur = 0u32;
    let mut start = 0usize;
    for (i, ch) in text.char_indices() {
        if ch == '\n' {
            if cur == line {
                break;
            }
            cur += 1;
            start = i + 1;
        }
    }
    if cur != line {
        return None;
    }
    let mut col = 0u32;
    for (j, c) in text[start..].char_indices() {
        if col >= character {
            return Some((start + j) as u32);
        }
        col += c.len_utf16() as u32;
    }
    Some(text.len() as u32)
}

/// Deepest non-trivia leaf token containing byte offset `off`.
fn leaf_at(root: &SyntaxNode, off: u32) -> Option<SyntaxNode> {
    for d in root.descendants() {
        if d.children().next().is_some() {
            continue; // not a leaf
        }
        match d.kind() {
            SyntaxKind::Whitespace | SyntaxKind::Comment | SyntaxKind::Eof => continue,
            _ => {}
        }
        let sp = d.span();
        if sp.start > off {
            break;
        }
        if sp.start <= off && off < sp.end {
            return Some(d);
        }
    }
    None
}

/// Hover text (markdown) for the token at byte offset `off`.
pub(crate) fn hover_at(db: &SourceDb, root: &SyntaxNode, off: u32) -> Option<String> {
    let leaf = leaf_at(root, off)?;
    let tok = leaf.text(db);
    // Nearest non-root ancestor gives the syntactic context.
    let mut ctx = leaf.parent();
    let mut ctx_kind = SyntaxKind::Root;
    let mut snippet = String::new();
    while let Some(n) = ctx {
        if n.kind() == SyntaxKind::Root || n.kind() == SyntaxKind::Name {
            ctx = n.parent();
            continue;
        }
        ctx_kind = n.kind();
        let t = n.text(db);
        let first = t.lines().next().unwrap_or("").trim();
        snippet = if first.len() > 80 {
            format!("{}...", &first[..80])
        } else {
            first.to_string()
        };
        break;
    }
    Some(format!(
        "`{}` — `{:?}`\n\n```\n{}\n```",
        tok, ctx_kind, snippet
    ))
}

/// Keywords after which an identifier is a declaration name.
const DECL_KEYWORDS: &[&str] = &[
    "module",
    "macromodule",
    "entity",
    "architecture",
    "process",
    "function",
    "task",
    "procedure",
    "package",
    "signal",
    "variable",
    "constant",
    "generic",
    "port",
    "type",
    "subtype",
    "component",
    "wire",
    "reg",
    "logic",
    "integer",
    "real",
    "genvar",
    "input",
    "output",
    "inout",
    "parameter",
    "localparam",
];

/// Go-to-definition: if the token at `off` is an identifier, find its
/// declaration in the same document (an `Ident` leaf preceded by a declaration
/// keyword). Returns the declaration span.
pub(crate) fn definition_at(db: &SourceDb, root: &SyntaxNode, off: u32) -> Option<Span> {
    let leaf = leaf_at(root, off)?;
    if leaf.kind() != SyntaxKind::Ident {
        return None;
    }
    let name = leaf.text(db);
    if DECL_KEYWORDS.contains(&name.to_ascii_lowercase().as_str()) {
        return Some(leaf.span()); // cursor on the keyword itself
    }
    let mut prev: Option<String> = None;
    for d in root.descendants() {
        if d.children().next().is_some() {
            continue;
        }
        match d.kind() {
            SyntaxKind::Whitespace | SyntaxKind::Comment | SyntaxKind::Eof => continue,
            _ => {}
        }
        if d.kind() == SyntaxKind::Ident && d.text(db) == name {
            if let Some(p) = &prev {
                if DECL_KEYWORDS.contains(&p.to_ascii_lowercase().as_str()) {
                    return Some(d.span());
                }
            }
        }
        prev = Some(d.text(db).to_string());
    }
    None
}

pub(crate) fn location_json(uri: &str, text: &str, span: Span) -> Json {
    let pos = |off: u32| {
        let (l, c) = offset_to_position(text, off);
        Json::obj(vec![("line", Json::num(l)), ("character", Json::num(c))])
    };
    Json::obj(vec![
        ("uri", Json::str(uri)),
        (
            "range",
            Json::obj(vec![
                ("start", pos(span.start)),
                ("end", pos(span.end.max(span.start))),
            ]),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_are_utf16() {
        let text = "ab\n\u{e9}x\n";
        assert_eq!(offset_to_position(text, 0), (0, 0));
        assert_eq!(offset_to_position(text, 2), (0, 2));
        assert_eq!(offset_to_position(text, 3), (1, 0)); // after '\n'
        assert_eq!(offset_to_position(text, 4), (1, 1)); // é = 1 utf16 unit
        assert_eq!(offset_to_position(text, 6), (1, 2));
        let text = "a\u{1f600}b"; // emoji = 2 utf16 units
        assert_eq!(offset_to_position(text, 5), (0, 3));
    }

    #[test]
    fn uri_decoding() {
        assert_eq!(
            uri_to_path("file:///tmp/a%20b/x.v").unwrap(),
            PathBuf::from("/tmp/a b/x.v")
        );
        assert_eq!(
            uri_to_path("file:///x.vhd").unwrap(),
            PathBuf::from("/x.vhd")
        );
        assert!(uri_to_path("https://x").is_none());
    }

    #[test]
    fn position_offset_roundtrip_utf16() {
        let text = "ab\n\u{1f600}x\nlast";
        for off in [0usize, 1, 2, 3, 7, 8, 9, 12, 13] {
            let (l, c) = offset_to_position(text, off as u32);
            assert_eq!(
                position_to_offset(text, l, c),
                Some(off as u32),
                "off {}",
                off
            );
        }
        assert_eq!(position_to_offset(text, 2, 0), Some(9));
        assert_eq!(position_to_offset(text, 99, 0), None);
    }
}
