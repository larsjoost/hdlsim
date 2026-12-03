//! Unit tests for the Verilog preprocessor: `define`/macros, conditionals,
//! `include`, and backslash-newline splicing. Child module of
//! `verilog::preproc` (house pattern: tests stay colocated, split by area).

use super::*;
use crate::source::SourceDb;

fn run(src: &str) -> PreprocResult {
    let mut db = SourceDb::new();
    let id = db.add_file("t.v", src).expect("adds file");
    let mut macros = HashMap::new();
    let mut diags = Vec::new();
    let text = preprocess(id, db.file(id), &[], &mut macros, &mut diags);
    PreprocResult {
        text,
        diags,
        macros,
    }
}

#[test]
fn define_expands_object_like_macro() {
    // Directive lines are consumed entirely (including their newline).
    let r = run("`define W 8\nwire [`W-1:0] x;");
    assert_eq!(r.text, "wire [8-1:0] x;");
}

#[test]
fn ifdef_selects_branch() {
    let mut macros = HashMap::new();
    macros.insert(
        "VERBOSE".to_string(),
        Macro {
            formals: Vec::new(),
            body: String::new(),
        },
    );
    let src = "`ifdef VERBOSE\na\n`else\nb\n`endif\n";
    let mut db = SourceDb::new();
    let id = db.add_file("t.v", src).expect("adds file");
    let mut diags = Vec::new();
    let text = preprocess(id, db.file(id), &[], &mut macros, &mut diags);
    assert_eq!(text, "a\n");
}

#[test]
fn unknown_macro_left_alone() {
    let r = run("wire [`UNKNOWN:0] x;");
    assert!(r.text.contains("`UNKNOWN"));
}

#[test]
fn function_like_macro_substitutes_formals() {
    let r = run("`define ADD(a,b) ((a)+(b))\ny = `ADD(a, 4'd1);\n");
    assert_eq!(r.text, "y = ((a)+(4'd1));\n");
}

#[test]
fn function_like_macro_keeps_bracketed_comma() {
    // A comma inside braces belongs to one actual (LRM 19.3.1).
    let r = run("`define M(x) x\ny = `M({a, b});\n");
    assert_eq!(r.text, "y = {a, b};\n");
}

#[test]
fn function_like_macro_nested_calls() {
    let r = run("`define ADD(a,b) ((a)+(b))\n`define INC(x) `ADD(x, 1)\ny = `INC(q);\n");
    assert_eq!(r.text, "y = ((q)+(1));\n");
}

#[test]
fn function_like_macro_empty_actual() {
    let r = run("`define P(x) [x]\ny = `P();\n");
    assert_eq!(r.text, "y = [];\n");
}

#[test]
fn function_like_macro_missing_actual_is_empty() {
    let r = run("`define P(x, y) {x, y}\ny = `P(1);\n");
    assert_eq!(r.text, "y = {1, };\n");
}

#[test]
fn statement_position_macro_expands() {
    let r = run("`define MACRO_STMT assign y = a;\nmodule m;\n  `MACRO_STMT\nendmodule\n");
    assert_eq!(r.text, "module m;\n  assign y = a;\nendmodule\n");
}

#[test]
fn statement_position_function_like_macro_expands() {
    let r = run("`define CHK(c) if (!(c)) $fail;\nmodule m;\n  `CHK(x == 1)\nendmodule\n");
    assert_eq!(r.text, "module m;\n  if (!(x == 1)) $fail;\nendmodule\n");
}

#[test]
fn undefined_statement_macro_dropped() {
    let r = run("module m;\n  `NOT_DEFINED\nendmodule\n");
    assert_eq!(r.text, "module m;\nendmodule\n");
}

#[test]
fn object_like_macro_name_takes_bracket_body_verbatim() {
    // The `(` of an object-like macro's expansion is not an argument list.
    let r = run("`define PAIR (a, b)\ny = `PAIR;\n");
    assert_eq!(r.text, "y = (a, b);\n");
}

#[test]
fn formal_shadows_same_named_macro() {
    // The formal wins over a same-named macro (substitution first).
    let r = run("`define B 5\n`define F(B) B+1\ny = `F(2);\n");
    assert_eq!(r.text, "y = 2+1;\n");
}

#[test]
fn splice_removes_backtick_backtick() {
    let r = run("`define CAT(a, b) a``b\ny = `CAT(pre, post);\n");
    assert_eq!(r.text, "y = prepost;\n");
}

#[test]
fn recursive_macro_stops_with_diagnostic() {
    // Direct recursion: the body is its own reference.
    let r = run("`define R `R\nx = `R;\n");
    assert!(r.text.contains("`R"), "reference left in place: {}", r.text);
    assert!(
        r.diags.iter().any(|d| d.code == "W0203"),
        "recursion reported: {:?}",
        r.diags
    );
}

#[test]
fn growing_recursive_macro_hits_cap_with_diagnostic() {
    let r = run("`define R x`R\nx = `R;\n");
    assert!(
        r.diags.iter().any(|d| d.code == "W0203"),
        "recursion reported: {:?}",
        r.diags
    );
}

#[test]
fn function_like_macro_not_expanded_without_args() {
    // Missing argument list: the reference stays for the parser to flag.
    let r = run("`define ADD(a,b) ((a)+(b))\ny = `ADD;\n");
    assert!(r.text.contains("`ADD"), "{}", r.text);
}

#[test]
fn define_inside_inactive_ifdef_not_stored() {
    let r = run("`ifdef NOPE\n`define W 16\n`endif\nwire [`W:0] x;\n");
    assert!(r.text.contains("`W"), "{}", r.text);
}

#[test]
fn macro_defined_after_use_in_later_line_expands() {
    let r = run("`define A `B\n`define B 1\nx = `A;\n");
    assert_eq!(r.text, "x = 1;\n");
}

#[test]
fn define_with_backslash_continuations_joins_body() {
    // LRM 19.3.2: a `\` immediately before the newline splices the next
    // physical line into the macro definition (xpm_cdc.sv style).
    let r = run("`define REG(clk, q, d) \\\n  always @(posedge clk) \\\n    q <= d;\nmodule m;\n  `REG(c, r, x)\nendmodule\n");
    assert_eq!(
        r.text,
        "module m;\n  always @(posedge c)     r <= x;\nendmodule\n"
    );
    assert!(!r.text.contains('\\'), "continuation removed: {}", r.text);
}

#[test]
fn backslash_continuation_splices_string_literal() {
    // A `\`-newline inside a string literal is deleted too (phase 1).
    let r = run("module m;\n  $display(\"ab\\\ncd\");\nendmodule\n");
    assert!(r.text.contains("\"ab"), "{}", r.text);
    assert!(!r.text.contains("ab\\"), "{}", r.text);
}

#[test]
fn formal_does_not_match_identifier_tail() {
    // The formal `d` must not substitute inside the identifier `end`.
    let r = run("`define M(q, d) q <= d; end\nmodule m;\n  `M(src_ff, src_in)\nendmodule\n");
    assert_eq!(r.text, "module m;\n  src_ff <= src_in; end\nendmodule\n");
}
