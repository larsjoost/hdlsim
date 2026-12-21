`timescale 1ns/1ps
module pow_wide;
    reg [64:0] a;
    reg [31:0] b;
    reg [64:0] y;
    initial begin
        a = 2; b = 1; y = a ** b;
        if (y !== 2) $display("FAIL pow wide y=%h", y);
        else $display("PASS pow wide fallback");
        $finish;
    end
endmodule
