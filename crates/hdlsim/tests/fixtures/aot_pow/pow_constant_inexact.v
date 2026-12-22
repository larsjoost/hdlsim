`timescale 1ns/1ps
module pow_constant_inexact;
    reg [3:0] y;
    initial begin
        y = { (2 ** (6 / 3)) { 1'b1 } };
        if (y !== 4'hf) $display("FAIL pow constant inexact y=%h", y);
        else $display("PASS pow constant inexact fallback");
        $finish;
    end
endmodule
