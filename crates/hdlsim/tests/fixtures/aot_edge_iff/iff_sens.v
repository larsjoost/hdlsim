`timescale 1ns/1ps
module iff_sens;
    reg clk = 0;
    reg en = 0;
    reg [7:0] q = 0;
    always #5 clk = ~clk;
    always @(posedge clk iff en) q <= q + 1;
    initial begin
        #12; en = 1;
        #10; en = 0;
        #10; en = 1;
        #10; en = 0;
        #10;
        if (q == 2) $display("PASS iff sens");
        else $display("FAIL iff sens q=%0d", q);
        $finish;
    end
endmodule
