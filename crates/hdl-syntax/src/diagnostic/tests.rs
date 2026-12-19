//! Tests for the diagnostic renderer. Split from `diagnostic.rs` to keep
//! the module under its standards baseline.

use super::*;

#[test]
fn capture_collects_rendered_output() {
    let mut db = SourceDb::new();
    let id = db
        .add_file("t.vhd".to_string(), "entity e is end;\n".to_string())
        .unwrap();
    let mut ds = Diagnostics::new();
    ds.push(Diagnostic::error("E0401", None, "unknown identifier 'x'"));
    set_capture(false);
    assert_eq!(take_capture(), "");
    set_capture(true);
    let rendered = ds.render_all(&db);
    assert!(rendered.contains("unknown identifier 'x'"));
    let cap = take_capture();
    assert!(cap.contains("unknown identifier 'x'"));
    assert_eq!(take_capture(), ""); // taken
    set_capture(false);
    ds.render_all(&db);
    assert_eq!(take_capture(), "");
    let _ = id;
}

use crate::source::FileId;

#[test]
fn renders_location_and_caret() {
    let mut db = SourceDb::new();
    db.add_file("t.v", "module m;\n  wire x\nendmodule\n")
        .unwrap();
    let d = Diagnostic::error(
        "E0001",
        Some(Span::new(FileId(0), 13, 16)),
        "missing semicolon",
    )
    .with_help("add `;` here");
    let out = d.render_with(&db, false);
    // Exact rustc layout: header, --> line, gutter, source, carets, help.
    let expected = "error[E0001]: missing semicolon\n  --> t.v:2:4\n   |\n 2 |   wire x\n   |    ^^^\n   |\n   = help: add `;` here";
    assert_eq!(out, expected);
}

#[test]
fn render_colorizes_by_severity_when_enabled() {
    let mut db = SourceDb::new();
    db.add_file("t.v", "module m;\n  wire x\nendmodule\n")
        .unwrap();
    let mut ds = Diagnostics::new();
    ds.push(Diagnostic::error(
        "E0301",
        Some(crate::source::Span::new(crate::source::FileId(0), 12, 17)),
        "expected `;`",
    ));
    ds.push(Diagnostic::warning("W0001", None, "careful"));
    // Use the explicit on/off variants so the test does not race on the
    // global color mode with other tests.
    let plain = ds.render_all_with(&db, false);
    assert!(!plain.contains("\x1b["), "{}", plain);
    let colored = ds.render_all_with(&db, true);
    assert!(
        colored.contains("\x1b[1;31merror[E0301]:\x1b[0m"),
        "{}",
        colored
    );
    assert!(colored.contains("\x1b[1;31m^^^^^\x1b[0m"), "{}", colored);
    assert!(
        colored.contains("\x1b[1;33mwarning[W0001]:\x1b[0m"),
        "{}",
        colored
    );
    assert!(
        colored.contains("\x1b[1;31merror: could not compile due to 1 previous error\x1b[0m"),
        "{}",
        colored
    );
    assert!(
        colored.contains("\x1b[1;33mwarning: 1 warning generated\x1b[0m"),
        "{}",
        colored
    );
    // Forced off: no escapes.
    let off = ds.render_all_with(&db, false);
    assert!(!off.contains("\x1b["), "{}", off);
}

#[test]
fn render_all_appends_rustc_style_summary() {
    let mut db = SourceDb::new();
    db.add_file("t.v", "module m;\nendmodule\n").unwrap();
    let mut ds = Diagnostics::new();
    ds.push(Diagnostic::error("E0001", None, "e1"));
    ds.push(Diagnostic::error("E0002", None, "e2"));
    ds.push(Diagnostic::warning("W0001", None, "w"));
    let out = ds.render_all(&db);
    assert!(
        out.contains("error: could not compile due to 2 previous errors"),
        "{}",
        out
    );
    assert!(out.contains("warning: 1 warning generated"), "{}", out);
}

#[test]
fn render_all_ends_with_newline() {
    let db = SourceDb::new();
    let mut ds = Diagnostics::new();
    ds.push(Diagnostic::error("E0001", None, "e1"));
    let out = ds.render_all_with(&db, false);
    assert!(
        out.ends_with("error: could not compile due to 1 previous error\n"),
        "{}",
        out
    );
    // Empty diagnostics still render as an empty string.
    assert_eq!(Diagnostics::new().render_all_with(&db, false), "");
}

#[test]
fn render_json_emits_stable_fields() {
    let mut db = SourceDb::new();
    db.add_file("t.v", "module m;\n  wire x\nendmodule\n")
        .unwrap();
    let d = Diagnostic::error(
        "E0001",
        Some(Span::new(FileId(0), 13, 16)),
        "missing semicolon",
    )
    .with_help("add `;` here");
    assert_eq!(
        d.render_json(&db),
        r#"{"code":"E0001","severity":"error","message":"missing semicolon","file":"t.v","line":2,"column":4,"byte_start":13,"byte_end":16,"help":"add `;` here"}"#
    );
}

#[test]
fn render_json_nulls_without_span_and_escapes() {
    let db = SourceDb::new();
    let d = Diagnostic::warning("W0001", None, "trailing \"ws\"\n\tline");
    assert_eq!(
        d.render_json(&db),
        r#"{"code":"W0001","severity":"warning","message":"trailing \"ws\"\n\tline","file":null,"line":null,"column":null,"byte_start":null,"byte_end":null,"help":null}"#
    );
}

#[test]
fn render_all_json_is_json_lines() {
    let mut db = SourceDb::new();
    db.add_file("t.v", "module m;\nendmodule\n").unwrap();
    let mut ds = Diagnostics::new();
    ds.push(Diagnostic::error("E0001", None, "e1"));
    ds.push(Diagnostic::warning("W0001", None, "w1"));
    let out = ds.render_all_json(&db);
    let lines: Vec<&str> = out.trim_end().split('\n').collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with(r#"{"code":"E0001","severity":"error""#));
    assert!(lines[1].starts_with(r#"{"code":"W0001","severity":"warning""#));
    assert!(out.ends_with('\n'));
    assert_eq!(Diagnostics::new().render_all_json(&db), "");
}

#[test]
fn has_errors_tracks_severity() {
    let mut ds = Diagnostics::new();
    assert!(!ds.has_errors());
    ds.push(Diagnostic::warning("W0001", None, "w"));
    assert!(!ds.has_errors());
    ds.push(Diagnostic::error("E0001", None, "e"));
    assert!(ds.has_errors());
}

#[test]
fn render_dedups_identical_diagnostics_with_note() {
    let mut db = SourceDb::new();
    let id1 = db.add_file("./pkg/unit.vhd", "line1\nline2\n").unwrap();
    let id2 = db.add_file("pkg/unit.vhd", "line1\nline2\n").unwrap();
    let mut ds = Diagnostics::new();
    ds.push(Diagnostic::warning(
        "W0401",
        Some(Span::new(id1, 0, 5)),
        "constant initializer is not constant",
    ));
    ds.push(Diagnostic::warning(
        "W0401",
        Some(Span::new(id2, 0, 5)),
        "constant initializer is not constant",
    ));
    let out = ds.render_all_with(&db, false);
    assert_eq!(out.matches("W0401").count(), 1, "{out}");
    assert!(out.contains("repeated 1×"), "{out}");
    assert!(out.contains("1 warning generated"), "{out}");
}

#[test]
fn render_json_dedups_with_repeated_field() {
    let mut db = SourceDb::new();
    let id1 = db.add_file("./pkg/unit.vhd", "line1\n").unwrap();
    let id2 = db.add_file("pkg/unit.vhd", "line1\n").unwrap();
    let mut ds = Diagnostics::new();
    ds.push(Diagnostic::warning(
        "W0401",
        Some(Span::new(id1, 0, 5)),
        "msg",
    ));
    ds.push(Diagnostic::warning(
        "W0401",
        Some(Span::new(id2, 0, 5)),
        "msg",
    ));
    let out = ds.render_all_json(&db);
    let lines: Vec<&str> = out.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 1, "{out}");
    assert!(lines[0].contains("\"repeated\":1"), "{out}");
}

#[test]
fn distinct_diagnostics_are_not_deduped() {
    let mut db = SourceDb::new();
    let id = db.add_file("pkg/unit.vhd", "line1\nline2\n").unwrap();
    let mut ds = Diagnostics::new();
    ds.push(Diagnostic::warning(
        "W0401",
        Some(Span::new(id, 0, 5)),
        "msg one",
    ));
    ds.push(Diagnostic::warning(
        "W0402",
        Some(Span::new(id, 0, 5)),
        "msg two",
    ));
    ds.push(Diagnostic::warning(
        "W0401",
        Some(Span::new(id, 6, 10)),
        "msg three",
    ));
    let out = ds.render_all_with(&db, false);
    assert_eq!(out.matches("W040").count(), 3, "{out}");
    assert!(!out.contains("repeated"), "{out}");
    assert!(out.contains("3 warnings generated"), "{out}");
}
