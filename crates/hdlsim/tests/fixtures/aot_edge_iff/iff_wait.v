`timescale 1ns/1ps
module iff_wait;
    reg clk = 0;
    reg en = 0;
    reg [7:0] q = 0;
    always #5 clk = ~clk;
    initial begin
        #12; en = 1;
        #10; en = 0;
        #10; en = 1;
        #10; en = 0;
    end
    initial begin
        @(posedge clk iff en); q = q + 1;
        @(posedge clk iff en); q = q + 1;
        @(posedge clk); q = q + 1;
        #1;
        if (q == 3) $display("PASS iff wait");
        else $display("FAIL iff wait q=%0d", q);
        $finish;
    end
endmodule
