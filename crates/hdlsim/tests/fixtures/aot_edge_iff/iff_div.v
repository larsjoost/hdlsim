`timescale 1ns/1ps
module iff_div;
    reg clk = 0;
    reg [7:0] en = 0;
    reg [7:0] q = 0;
    always #5 clk = ~clk;
    initial begin
        #12; en = 4;
        #10; en = 0;
        #10; en = 2;
        #10; en = 0;
    end
    initial begin
        @(posedge clk iff (en / 2)); q = q + 1;
        @(posedge clk iff (en / 2)); q = q + 1;
        #1;
        if (q == 2) $display("PASS iff div");
        else $display("FAIL iff div q=%0d", q);
        $finish;
    end
endmodule
