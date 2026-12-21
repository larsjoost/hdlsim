`timescale 1ns/1ps
module iff_unsupported;
    reg clk = 0;
    always #5 clk = ~clk;
    initial begin
        @(posedge clk iff $realtime);
        $display("PASS iff unsupported fallback");
        $finish;
    end
endmodule
