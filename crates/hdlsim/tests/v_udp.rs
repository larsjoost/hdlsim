//! User-defined primitives (IEEE 1364-2005 ch. 9): combinational UDPs
//! (named, unnamed, multi-instance, and range/vector forms) and sequential
//! UDPs with edge-sensitive and level-sensitive table entries.

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn run_src(name: &str, src: &str) -> String {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!(
        "hdlsim_vudp_{}_{}_{}.v",
        std::process::id(),
        n,
        name
    ));
    std::fs::write(&p, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb", "--max-time", "1us"])
        .arg(&p)
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    let _ = std::fs::remove_file(&p);
    text
}

fn assert_pass(name: &str, src: &str) {
    let out = run_src(name, src);
    assert!(
        out.lines().any(|l| l.trim() == "PASS"),
        "{}: expected a PASS line, got:\n{}",
        name,
        out
    );
    assert!(
        !out.contains("error"),
        "{}: unexpected compile error:\n{}",
        name,
        out
    );
}

const UDP_AND: &str = r#"
primitive udp_and(o, a, b);
  output o;
  input a, b;
  table
    0 0 : 0;
    0 1 : 0;
    1 0 : 0;
    1 1 : 1;
    x 0 : 0;
    0 x : 0;
    x 1 : x;
    1 x : x;
    x x : x;
  endtable
endprimitive
"#;

#[test]
fn udp_combinational_named_unnamed_multi_instance() {
    assert_pass(
        "udp_comb",
        &format!(
            r#"`timescale 1ns/1ps
{UDP_AND}
module tb;
  reg a, b;
  wire o1, o2, o3;
  udp_and g1(o1, a, b);
  udp_and (o2, a, b), g3(o3, a, b);
  initial begin
    a = 0; b = 0; #1;
    if (o1 !== 1'b0 || o2 !== 1'b0 || o3 !== 1'b0) $error("00: %b %b %b", o1, o2, o3);
    a = 1; b = 1; #1;
    if (o1 !== 1'b1 || o2 !== 1'b1 || o3 !== 1'b1) $error("11: %b %b %b", o1, o2, o3);
    a = 1'bx; b = 1; #1;
    if (o1 !== 1'bx) $error("x1: %b", o1);
    a = 1; b = 0; #1;
    if (o2 !== 1'b0) $error("10: %b", o2);
    else $display("PASS");
    $finish;
  end
endmodule
"#
        ),
    );
}

#[test]
fn udp_combinational_range_and_vector_terminals() {
    assert_pass(
        "udp_range",
        r#"`timescale 1ns/1ps
primitive udp_not(o, a);
  output o;
  input a;
  table
    0 : 1;
    1 : 0;
    x : x;
  endtable
endprimitive
module tb;
  reg [3:0] a;
  wire [3:0] o;
  wire o1, o2;
  udp_not g[3:0](o, a);          // range instance: per-bit unroll
  udp_not g1(o1, a[0]), g2(o2, a[1]);  // multi-instance, bit selects
  initial begin
    a = 4'b0011; #1;
    if (o !== 4'b1100) $error("range: %b", o);
    else if (o1 !== 1'b0 || o2 !== 1'b0) $error("multi: %b %b", o1, o2);
    a = 4'b1010; #1;
    if (o !== 4'b0101) $error("range2: %b", o);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn udp_sequential_edge_triggered_dff() {
    assert_pass(
        "udp_seq",
        r#"`timescale 1ns/1ps
primitive udp_dff(q, clk, d);
  output q;
  input clk, d;
  reg q;
  initial q = 1'b0;
  table
    (01) 0 : ? : 0;
    (01) 1 : ? : 1;
    (0x) 0 : 0 : 0;
    (x0) 1 : 1 : 1;
    b    ? : ? : -;
  endtable
endprimitive
module tb;
  reg clk, d;
  wire q, q2;
  udp_dff ff(q, clk, d);
  udp_dff ff2(q2, clk, d);
  initial begin
    clk = 0; d = 1; #1;
    if (q !== 1'b0) $error("init: %b", q);
    clk = 1; #1;
    if (q !== 1'b1 || q2 !== 1'b1) $error("rise: %b %b", q, q2);
    d = 0; #1; clk = 0; #1;
    if (q !== 1'b1) $error("hold: %b", q);
    clk = 1; #1;
    if (q !== 1'b0) $error("rise2: %b", q);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn udp_sequential_level_sensitive_latch() {
    assert_pass(
        "udp_latch",
        r#"`timescale 1ns/1ps
primitive udp_latch(q, en, d);
  output q;
  input en, d;
  reg q;
  initial q = 1'b0;
  table
    1 0 : ? : 0;
    1 1 : ? : 1;
    0 ? : ? : -;
  endtable
endprimitive
module tb;
  reg en, d;
  wire q;
  udp_latch l(q, en, d);
  initial begin
    en = 0; d = 1; #1;
    if (q !== 1'b0) $error("closed: %b", q);
    en = 1; #1;
    if (q !== 1'b1) $error("open: %b", q);
    d = 0; #1;
    if (q !== 1'b0) $error("open0: %b", q);
    en = 0; d = 1; #1;
    if (q !== 1'b0) $error("closed hold: %b", q);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}
