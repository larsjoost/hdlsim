// $display %t (time format) and %v (strength) — IEEE 1800 Table 13-7.
`timescale 1ns/1ps
module tb_fmt;
  reg a = 1'b1;
  wire b = a;
  tri c = a;
  initial begin
    $display("T1=%t", $time);
    #5 $display("T2=%t V1=%v", $time, b);
    #5 $finish;
  end
endmodule
