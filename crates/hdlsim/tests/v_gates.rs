//! Verilog-2005 gate primitives and resolved nets (IEEE 1364-2005 ch. 7):
//! `and`/`nand`/`or`/`nor`/`xor`/`xnor`/`buf`/`not` (named, unnamed, and
//! multi-instance forms, with instance ranges), tri-state gates
//! `bufif*`/`notif*` driving z/x, `pullup`/`pulldown`, `supply0`/`supply1`,
//! `tran`/`tranif*` switches, and `wand`/`wor`/`tri`/`tri0`/`tri1`/`trireg`
//! multi-driver resolution.

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn run_src(name: &str, src: &str) -> String {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!(
        "hdlsim_vgates_{}_{}_{}.v",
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

#[test]
fn gate_primitives_named_unnamed_and_multi_instance() {
    assert_pass(
        "gates_basic",
        r#"`timescale 1ns/1ps
module tb;
  reg [3:0] a, b;
  wire [3:0] y, n, o, x, y2, z;
  and g(y, a, b);          // named, vector
  nand n(n, a, b);
  or   o(o, a, b);
  xor  x(x, a, b);
  and (y2, a[0], b[0]), g2(z, a[3], b[3]);  // unnamed + second instance
  initial begin
    a = 4'b1100; b = 4'b1010;
    #1;
    if (y !== 4'b1000) $error("and y=%b", y);
    else if (n !== 4'b0111) $error("nand n=%b", n);
    else if (o !== 4'b1110) $error("or o=%b", o);
    else if (x !== 4'b0110) $error("xor x=%b", x);
    else if (y2 !== 1'b0 || z !== 1'b1) $error("multi y2=%b z=%b", y2, z);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn gate_instance_range_and_buf_not_multi_output() {
    assert_pass(
        "gates_range",
        r#"`timescale 1ns/1ps
module tb;
  reg [3:0] a, b;
  wire [3:0] y, nb;
  reg en;
  wire o1, o2;
  and g[3:0] (y, a, b);       // per-bit instances
  not n[3:0] (nb, a);
  buf b1(o1, a[0]), b2(o2, a[1]);  // buf: outputs..., last terminal is the input
  initial begin
    a = 4'b1011; b = 4'b0111;
    #1;
    if (y !== (a & b)) $error("range and y=%b", y);
    else if (nb !== ~a) $error("range not nb=%b", nb);
    else if (o1 !== 1'b1 || o2 !== 1'b1) $error("buf multi o1=%b o2=%b", o1, o2);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn tristate_gates_bufif_notif() {
    assert_pass(
        "tristate",
        r#"`timescale 1ns/1ps
module tb;
  reg [7:0] d;
  reg en;
  wire [7:0] o1, o0, n1, n0;
  bufif1 b1(o1, d, en);
  bufif0 b0(o0, d, en);
  notif1 n(n1, d, en);
  notif0 m(n0, d, en);
  initial begin
    d = 8'hA5;
    en = 1; #1;
    if (o1 !== 8'hA5) $error("bufif1 on: %h", o1);
    else if (o0 !== 8'hzz) $error("bufif0 on: %h", o0);
    else if (n1 !== 8'h5A) $error("notif1 on: %h", n1);
    else if (n0 !== 8'hzz) $error("notif0 on: %h", n0);
    en = 0; #1;
    if (o1 !== 8'hzz) $error("bufif1 off: %h", o1);
    else if (o0 !== 8'hA5) $error("bufif0 off: %h", o0);
    else if (n1 !== 8'hzz) $error("notif1 off: %h", n1);
    else if (n0 !== 8'h5A) $error("notif0 off: %h", n0);
    en = 1'bx; #1;
    if (o1 !== 8'hxx) $error("bufif1 x-ctrl: %h", o1);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn resolved_nets_wand_wor_tri() {
    assert_pass(
        "resolved",
        r#"`timescale 1ns/1ps
module tb;
  wand [7:0] wa;
  wor  [7:0] wo;
  tri  [7:0] wt;
  reg  [7:0] a, b;
  assign wa = a;
  assign wa = b;
  assign wo = a;
  assign wo = b;
  assign wt = a;
  assign wt = b;
  initial begin
    a = 8'hF0; b = 8'h0F; #1;
    if (wa !== 8'h00) $error("wand F0&0F: %h", wa);
    else if (wo !== 8'hFF) $error("wor F0|0F: %h", wo);
    else if (wt !== 8'hxx) $error("tri conflict: %h", wt);
    a = 8'hFF; b = 8'hFF; #1;
    if (wa !== 8'hFF || wo !== 8'hFF || wt !== 8'hFF) $error("all-ones %h %h %h", wa, wo, wt);
    a = 8'hzz; b = 8'h00; #1;
    if (wa !== 8'h00) $error("wand z&0: %h", wa);
    else if (wo !== 8'h00) $error("wor z|0: %h", wo);
    else if (wt !== 8'h00) $error("tri z/0: %h", wt);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn pullup_pulldown_supply_and_idle_nets() {
    assert_pass(
        "pull_supply",
        r#"`timescale 1ns/1ps
module tb;
  tri1  t1;
  tri0  t0;
  tri   tz;
  tri [7:0] bus;
  wand  w;
  reg   d;
  reg [7:0] drv;
  pullup (t1);
  pulldown (w);
  supply0 gnd;
  supply1 vdd;
  bufif1 bf(bus, drv, d);
  initial begin
    #1;
    if (t1 !== 1'b1) $error("tri1 idle: %b", t1);
    else if (t0 !== 1'b0) $error("tri0 idle: %b", t0);
    else if (tz !== 1'bz) $error("tri idle: %b", tz);
    else if (w !== 1'b0) $error("wand pulldown idle: %b", w);
    else if (gnd !== 1'b0 || vdd !== 1'b1) $error("supply: %b %b", gnd, vdd);
    d = 1; drv = 8'h3C; #1;
    if (bus !== 8'h3C) $error("bus on: %h", bus);
    d = 0; #1;
    if (bus !== 8'hzz) $error("bus off: %h", bus);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn tran_and_tranif_switches() {
    assert_pass(
        "tran",
        r#"`timescale 1ns/1ps
module tb;
  tri a, b;
  reg d, en;
  tran t0(a, b);
  assign a = d;
  initial begin
    d = 1; #1;
    if (a !== 1'b1 || b !== 1'b1) $error("tran on: a=%b b=%b", a, b);
    d = 0; #1;
    if (a !== 1'b0 || b !== 1'b0) $error("tran follow: a=%b b=%b", a, b);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
    assert_pass(
        "tranif",
        r#"`timescale 1ns/1ps
module tb;
  tri a, b;
  reg d, en;
  tranif1 t(a, b, en);
  assign a = d;
  initial begin
    d = 1; en = 1; #1;
    if (a !== 1'b1 || b !== 1'b1) $error("tranif on: a=%b b=%b", a, b);
    en = 0; #1;
    if (b !== 1'bz) $error("tranif off b: %b", b);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn gates_inside_generate_for() {
    assert_pass(
        "gen_gates",
        r#"`timescale 1ns/1ps
module tb;
  reg [3:0] a;
  wire [3:0] y;
  genvar i;
  generate for (i = 0; i < 4; i = i + 1) begin : lane
    buf g(y[i], a[i]);
  end endgenerate
  initial begin
    a = 4'b0101; #1;
    if (y !== 4'b0101) $error("gen buf y=%b", y);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn assign_gate_and_net_delays() {
    // `assign #d`, gate `#d`, and net `wire #d` all delay the output.
    assert_pass(
        "assign_delay",
        r#"`timescale 1ns/1ps
module tb;
  reg a;
  wire wa, wg, wn;
  assign #5 wa = a;
  and #5 g(wg, a, a);
  wire #5 wn;
  assign wn = a;
  initial begin
    a = 1; #1;
    if (wa !== 1'bx || wg !== 1'bx || wn !== 1'bx) $error("t=1: %b %b %b", wa, wg, wn);
    #5;
    if (wa !== 1'b1 || wg !== 1'b1 || wn !== 1'b1) $error("t=6: %b %b %b", wa, wg, wn);
    a = 0; #1;
    if (wa !== 1'b1) $error("t=7 hold: %b", wa);
    #5;
    if (wa !== 1'b0 || wg !== 1'b0 || wn !== 1'b0) $error("t=12: %b %b %b", wa, wg, wn);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn net_drive_strengths_in_declarations() {
    assert_pass(
        "decl_strengths",
        r#"`timescale 1ns/1ps
module tb;
  wire (pull0) w0;
  wire (pull1) w1;
  wire (strong1, pull0) [3:0] w2;
  reg d;
  wire (pull1) driven;
  assign driven = d;
  initial begin
    d = 0; #1;
    if (w0 !== 1'b0 || w1 !== 1'b1 || w2 !== 4'b0000) $error("pulls: %b %b %b", w0, w1, w2);
    else if (driven !== 1'b0) $error("driver beats pull: %b", driven);
    d = 1; #1;
    if (driven !== 1'b1) $error("driven=1: %b", driven);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}

#[test]
fn module_instance_range_unrolls_per_bit() {
    assert_pass(
        "inst_range",
        r#"`timescale 1ns/1ps
module inv(input wire a, output wire y);
  assign y = ~a;
endmodule
module tb;
  reg [3:0] a;
  wire [3:0] y;
  inv g[3:0](a, y);   // per-bit instances: y[i] = ~a[i]
  initial begin
    a = 4'b0000; #1;
    if (y !== 4'b1111) $error("y=%b", y);
    a = 4'b1010; #1;
    if (y !== 4'b0101) $error("y=%b", y);
    else $display("PASS");
    $finish;
  end
endmodule
"#,
    );
}
