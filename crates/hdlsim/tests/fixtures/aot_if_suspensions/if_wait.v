`timescale 1ns/1ps
module if_wait;
  reg clk;
  reg sel;
  reg [7:0] result;

  initial begin
    clk = 0;
    sel = 0;
    result = 0;
  end

  always #5 clk = ~clk;

  initial begin
    if (sel == 0) begin
      @(posedge clk); result = 1;
    end else begin
      #20; result = 99;
    end
    result = result + 1;
    if (result == 2)
      $display("PASS if wait");
    else
      $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
