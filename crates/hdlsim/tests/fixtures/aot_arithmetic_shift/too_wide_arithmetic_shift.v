`timescale 1ns/1ps
module too_wide_arithmetic_shift;
  reg [64:0] a;
  reg [64:0] b;
  reg [127:0] r;
  reg [7:0] sh;
  initial begin
    a = 65'h1ffffffffffffffff;
    b = 65'h0ffffffffffffffff;
    sh = 1;
    #1; r = {a, b} >>> sh;
    if (r !== 128'hffffffffffffffff7fffffffffffffff) $display("FAIL too wide arithmetic shift fallback r=%h", r);
    else $display("PASS too wide arithmetic shift fallback");
    $finish;
  end
endmodule
