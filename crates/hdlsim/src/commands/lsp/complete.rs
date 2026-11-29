//! Completion support for the LSP: the Verilog/VHDL keyword tables and the
//! item builder that merges keywords with every identifier already used in
//! the document, filtered by the typed prefix (case-insensitive).

use crate::json::{Json, JsonCtor};
use hdl_syntax::kinds::SyntaxKind;
use hdl_syntax::language::Language;

use super::analysis::parse_root;

/// Identifier characters being typed at `off` (the prefix up to the cursor).
pub(crate) fn ident_prefix(text: &str, off: usize) -> String {
    let b = text.as_bytes();
    let end = off.min(b.len());
    let mut start = end;
    while start > 0 && (b[start - 1].is_ascii_alphanumeric() || b[start - 1] == b'_') {
        start -= 1;
    }
    text[start..end].to_string()
}

const VERILOG_KEYWORDS: &[&str] = &[
    "always",
    "and",
    "assign",
    "begin",
    "buf",
    "bufif0",
    "bufif1",
    "case",
    "casex",
    "casez",
    "default",
    "end",
    "endcase",
    "endfunction",
    "endgenerate",
    "endmodule",
    "endtask",
    "else",
    "for",
    "forever",
    "fork",
    "function",
    "generate",
    "genvar",
    "if",
    "inout",
    "input",
    "integer",
    "join",
    "localparam",
    "module",
    "nand",
    "negedge",
    "nor",
    "not",
    "notif0",
    "notif1",
    "or",
    "output",
    "parameter",
    "posedge",
    "pulldown",
    "pullup",
    "real",
    "reg",
    "repeat",
    "signed",
    "supply0",
    "supply1",
    "task",
    "time",
    "tri",
    "tri0",
    "tri1",
    "unsigned",
    "wait",
    "wand",
    "while",
    "wire",
    "wor",
    "xnor",
    "xor",
];

const VHDL_KEYWORDS: &[&str] = &[
    "abs",
    "after",
    "alias",
    "all",
    "and",
    "architecture",
    "array",
    "assert",
    "attribute",
    "begin",
    "block",
    "body",
    "buffer",
    "bus",
    "case",
    "component",
    "configuration",
    "constant",
    "disconnect",
    "downto",
    "else",
    "elsif",
    "end",
    "entity",
    "exit",
    "file",
    "for",
    "function",
    "generate",
    "generic",
    "group",
    "guarded",
    "if",
    "impure",
    "in",
    "inertial",
    "inout",
    "is",
    "label",
    "library",
    "linkage",
    "loop",
    "map",
    "mod",
    "nand",
    "new",
    "next",
    "nor",
    "not",
    "null",
    "of",
    "on",
    "open",
    "or",
    "others",
    "out",
    "package",
    "port",
    "postponed",
    "procedure",
    "process",
    "pure",
    "range",
    "record",
    "register",
    "reject",
    "rem",
    "report",
    "return",
    "rol",
    "ror",
    "select",
    "severity",
    "signal",
    "shared",
    "sla",
    "sll",
    "sra",
    "srl",
    "subtype",
    "then",
    "to",
    "transport",
    "type",
    "unaffected",
    "units",
    "until",
    "use",
    "variable",
    "wait",
    "when",
    "while",
    "with",
    "xnor",
    "xor",
];

/// Build completion items: language keywords (kind 14) plus every identifier
/// already used in the document (kind 6), filtered by the typed prefix
/// (case-insensitive), deduped, sorted. Keywords win over identifiers.
pub(crate) fn completion_items(
    lang: Language,
    path: &std::path::Path,
    text: &str,
    prefix: &str,
) -> Vec<Json> {
    let kws: &[&str] = match lang {
        Language::Verilog => VERILOG_KEYWORDS,
        Language::Vhdl => VHDL_KEYWORDS,
    };
    let mut kinds: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    for k in kws {
        kinds.insert(k.to_string(), 14); // CompletionItemKind.Keyword
    }
    if let Some((db, root, _)) = parse_root(path, text) {
        for d in root.descendants() {
            if d.kind() == SyntaxKind::Ident {
                kinds.entry(d.text(&db).to_string()).or_insert(6); // Variable
            }
        }
    }
    let pfx = prefix.to_ascii_lowercase();
    let mut items: Vec<(String, i64)> = kinds
        .into_iter()
        .filter(|(label, _)| pfx.is_empty() || label.to_ascii_lowercase().starts_with(&pfx))
        .collect();
    items.sort();
    items
        .into_iter()
        .map(|(label, kind)| {
            Json::obj(vec![("label", Json::str(label)), ("kind", Json::num(kind))])
        })
        .collect()
}
