`timescale 1ns/1ps
module aot_sva_concurrent;
    reg clk = 0;
    reg a = 0;
    wire b = a;
    always #5 clk = ~clk;
    assert property (@(posedge clk) a |-> b);
    initial begin
        #12 a = 1;
        #20 $display("PASS sva concurrent");
        #1 $finish;
    end
endmodule
