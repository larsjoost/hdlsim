`timescale 1ns/1ps
module aot_sva_delayed_fail;
    reg clk = 0;
    reg a = 0;
    reg b = 0;
    always #5 clk = ~clk;
    always @(posedge clk) b <= ~a;
    assert property (@(posedge clk) a |=> b);
    assert property (@(posedge clk) a |-> ##1 b);
    initial begin
        #12 a = 1;
        #20 $display("PASS sva delayed fail");
        #1 $finish;
    end
endmodule
