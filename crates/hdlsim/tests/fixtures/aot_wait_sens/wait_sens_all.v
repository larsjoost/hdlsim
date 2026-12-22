`timescale 1ns/1ps
module wait_sens_all;
  reg pulse = 0;

  always @* begin
    wait (pulse == 1);
  end

  initial begin
    #10 pulse = 1;
    #10 $display("PASS wait sensitivity all fallback");
    $finish;
  end
endmodule
