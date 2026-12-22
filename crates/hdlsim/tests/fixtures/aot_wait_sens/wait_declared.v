`timescale 1ns/1ps
module wait_declared_v;
  reg clk = 0;
  reg trig = 0;
  integer runs = 0;

  always @(clk) begin
    runs = runs + 1;
    wait (trig == 1);
  end

  initial begin
    #10 clk = 1;
    #5 if (runs !== 1) begin $display("FAIL parked declared edge"); $finish; end
    #5 trig = 1;
    #5 if (runs !== 1) begin $display("FAIL first declared park"); $finish; end
    #5 clk = 0; trig = 0;
    #5 if (runs !== 2) begin $display("FAIL declared restart"); $finish; end
    #5 trig = 1;
    #5 if (runs !== 2) begin $display("FAIL second declared park"); $finish; end
    #5 clk = 1;
    #5 if (runs !== 3) begin $display("FAIL second declared restart"); $finish; end
    #5 clk = 0; trig = 0;
    #5 if (runs !== 3) begin $display("FAIL false condition restart"); $finish; end
    #5 $display("PASS wait declared verilog");
    $finish;
  end
endmodule
