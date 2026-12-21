`timescale 1ns/1ps
module now_time;
  reg [63:0] stamp;
  initial begin
    #10; stamp = $time;
    if (stamp != 10000000) $display("FAIL %0d", stamp);
    else $display("PASS %0d", stamp);
    $finish;
  end
endmodule
