`timescale 1ns/1ps
module pow_too_wide;
    reg [64:0] a;
    reg [64:0] b;
    reg [64:0] y;
    initial begin
        a = 0;
        b = 2;
        y = {a, b} ** 1;
        if (y !== 2) $display("FAIL pow too wide y=%h", y);
        else $display("PASS pow too wide fallback");
        $finish;
    end
endmodule
