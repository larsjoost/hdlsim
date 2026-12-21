`timescale 1ns/1ps
module iff_sens_unsupported;
    reg clk = 0;
    reg [7:0] q = 0;
    always #5 clk = ~clk;
    always @(posedge clk iff $realtime) q <= q + 1;
    initial begin
        #12;
        if (q == 1) $display("PASS iff sens unsupported fallback");
        else $display("FAIL iff sens unsupported fallback q=%0d", q);
        $finish;
    end
endmodule
