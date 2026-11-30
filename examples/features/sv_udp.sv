// User-defined primitives (IEEE 1364-2005 ch. 9): a combinational UDP
// instantiated named/unnamed/multi-instance/with a range, and a sequential
// edge-triggered UDP with an `initial` state.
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
  endtable
endprimitive

primitive udp_dff(q, clk, d);
  output q;
  input clk, d;
  reg q;
  initial q = 1'b0;
  table
    (01) 0 : ? : 0;
    (01) 1 : ? : 1;
    b    ? : ? : -;
  endtable
endprimitive

module tb;
  reg [3:0] a, b;
  wire [3:0] y;
  wire o1, o2;
  reg clk, d;
  wire q;

  udp_and g[3:0](y, a, b);                 // range instance
  udp_and (o1, a[0], b[0]), g2(o2, a[1], b[1]);  // unnamed + multi-instance
  udp_dff ff(q, clk, d);                   // sequential UDP

  initial begin
    a = 4'b1110; b = 4'b1010; #1;
    if (y !== (a & b)) $error("udp range: %b", y);
    else if (o1 !== 1'b0 || o2 !== 1'b1) $error("udp multi: %b %b", o1, o2);
    clk = 0; d = 1; #1; clk = 1; #1;
    if (q !== 1'b1) $error("udp dff rise: %b", q);
    d = 0; #1; clk = 0; #1; clk = 1; #1;
    if (q !== 1'b0) $error("udp dff rise2: %b", q);
    else $display("PASS");
    $finish;
  end
endmodule
