// Bug-spec fixture v_sv_conn_open: SV instance port connections with an
// EMPTY actual — `.name ()` — are an explicitly UNCONNECTED port (IEEE
// 1800-2017 23.3.2.2: a port_connection may omit the expression), and a
// paren-less `.name` is the same-named SHORTHAND (23.3.2.4: `.name` is
// equivalent to `.name(name)`, resolved against the enclosing scope's
// signals, which include the parent's own ports). The vendor XPM
// xpm_fifo_axis instantiates xpm_fifo_base with `.full ()` / `.full_n ()`.
// Both parents must elaborate and produce the Questa ground-truth rows; the
// unconnected output port must not disturb the other connections. Ground
// truth (Questa 2021.4, see v_sv_conn_open.rs): R1 q4=0001, R2 q5=0001,
// DONE, exit 0.
module child4(input wire a, output wire b, output wire [3:0] c, input wire d);
  assign b = a & d;
  assign c = {4{a}};
endmodule

// Empty actual on an output port: `.b ()` is unconnected, the sibling
// named connections still bind.
module parent4(input wire s, output wire [3:0] q);
  wire t;
  child4 u_ch (
    .a (s),
    .b (),
    .c (t),
    .d (1'b1)
  );
  assign q = t;
endmodule

// Paren-less shorthand `.a` resolves to the parent's own input port `a`;
// the same instantiation also carries an empty actual.
module parent5(input wire a, output wire [3:0] q);
  wire t;
  child4 u_ch (
    .a,
    .b (),
    .c (t),
    .d (1'b1)
  );
  assign q = t;
endmodule

module tb_conn_open;
  reg s = 1'b0;
  wire [3:0] q4, q5;
  parent4 u_p4 (.s(s), .q(q4));
  parent5 u_p5 (.a(s), .q(q5));
  initial begin
    #1; s = 1'b1;
    #1 $display("R1 q4=%b", q4);
    #1 $display("R2 q5=%b", q5);
    #1 $display("DONE");
    $finish;
  end
endmodule
