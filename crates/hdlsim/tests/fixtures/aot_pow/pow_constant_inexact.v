`timescale 1ns/1ps
module pow_constant_inexact;
    reg [7:0] y;
    initial begin
        y = { (65'd2 ** 4'd3) { 1'b1 } };
        if (y !== 8'hff) $display("FAIL pow constant inexact y=%h", y);
        else $display("PASS pow constant inexact fallback");
        $finish;
    end
endmodule
