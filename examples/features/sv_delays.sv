// Verilog-2005 delays and drive strengths (IEEE 1364-2005 ch. 6/7):
// `assign #d`, gate `#d`, net `wire #d`, declaration strengths
// `wire (pull1) w;`, and a module instance range `m g[3:0](a, y);`.
`timescale 1ns/1ps

module inv(input wire a, output wire y);
  assign y = ~a;
endmodule

module tb;
  reg a;
  wire wa, wg, wn;
  reg [3:0] din;
  wire [3:0] dout;
  wire (pull1) idle;
  wire (pull0) low;

  assign #5 wa = a;      // delayed continuous assign
  and #5 g(wg, a, a);    // delayed gate instance
  wire #5 wn;            // net delay
  assign wn = a;
  inv u[3:0](din, dout); // instance range: dout[i] = ~din[i]

  initial begin
    a = 1; din = 4'b1010; #1;
    if (wa !== 1'bx || wg !== 1'bx || wn !== 1'bx)
      $error("delays not applied at t=1: %b %b %b", wa, wg, wn);
    else if (dout !== 4'b0101) $error("range: %b", dout);
    else if (idle !== 1'b1 || low !== 1'b0) $error("pulls: %b %b", idle, low);
    #5;
    if (wa !== 1'b1 || wg !== 1'b1 || wn !== 1'b1)
      $error("delays missing at t=6: %b %b %b", wa, wg, wn);
    else $display("PASS");
    $finish;
  end
endmodule
