//! Diagnostic dedup: key extraction and path canonicalization.
//! The same diagnostic reached through different library path mappings
//! (absolute with `./`, relative, ...) shares one key, so it prints once.

use super::Diagnostic;
use crate::source::SourceDb;

/// Dedup key for a diagnostic: (code, canonical path, span start, span end).
/// Diagnostics with no span key on (code, "", 0, 0) — same code without a
/// location dedups together.
pub(super) fn dedup_key(d: &Diagnostic, db: &SourceDb) -> (String, String, u32, u32) {
    let path = match &d.span {
        Some(sp) => canonical_path(db.file(sp.file).name()),
        None => String::new(),
    };
    let (start, end) = d.span.map(|sp| (sp.start, sp.end)).unwrap_or((0, 0));
    (d.code.to_string(), path, start, end)
}

/// Lexically canonicalize a path for dedup comparison: resolve `.` and `..`
/// components, strip trailing slashes, and prefer forward slashes. Purely
/// lexical — the file may not exist on disk (it lives in the SourceDb).
fn canonical_path(name: &str) -> String {
    let normalized = name.replace('\\', "/");
    let absolute = normalized.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for comp in normalized.split('/') {
        match comp {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Span;

    #[test]
    fn canonical_path_resolves_dot_and_dotdot() {
        assert_eq!(canonical_path("./pkg/unit.vhd"), "pkg/unit.vhd");
        assert_eq!(canonical_path("pkg/./unit.vhd"), "pkg/unit.vhd");
        assert_eq!(canonical_path("pkg/../pkg/unit.vhd"), "pkg/unit.vhd");
        assert_eq!(canonical_path("/abs/pkg/unit.vhd"), "/abs/pkg/unit.vhd");
        assert_eq!(canonical_path("pkg//unit.vhd"), "pkg/unit.vhd");
        assert_eq!(canonical_path("pkg\\unit.vhd"), "pkg/unit.vhd");
    }

    #[test]
    fn dedup_key_canonicalizes_path_spellings() {
        let mut db = SourceDb::new();
        let id1 = db.add_file("./pkg/unit.vhd", "x").unwrap();
        let id2 = db.add_file("pkg/unit.vhd", "x").unwrap();
        let id3 = db.add_file("pkg/./unit.vhd", "x").unwrap();
        let id4 = db.add_file("pkg/sub/../unit.vhd", "x").unwrap();
        let d1 = Diagnostic::warning("W0401", Some(Span::new(id1, 10, 20)), "msg");
        let d2 = Diagnostic::warning("W0401", Some(Span::new(id2, 10, 20)), "msg");
        let d3 = Diagnostic::warning("W0401", Some(Span::new(id3, 10, 20)), "msg");
        let d4 = Diagnostic::warning("W0401", Some(Span::new(id4, 10, 20)), "msg");
        assert_eq!(dedup_key(&d1, &db), dedup_key(&d2, &db));
        assert_eq!(dedup_key(&d2, &db), dedup_key(&d3, &db));
        assert_eq!(dedup_key(&d3, &db), dedup_key(&d4, &db));
    }
}
