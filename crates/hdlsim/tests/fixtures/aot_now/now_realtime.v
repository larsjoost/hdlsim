`timescale 1ns/1ps
module now_realtime;
  real stamp;
  initial begin
    #10; stamp = $realtime;
    $display("PASS realtime fallback");
    $finish;
  end
endmodule
