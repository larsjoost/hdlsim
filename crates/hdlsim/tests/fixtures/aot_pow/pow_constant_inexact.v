`timescale 1ns/1ps
module pow_constant_inexact;
    reg [63:0] y;
    initial begin
        y = { (4'd2 ** ($signed(4'd3) * $signed(4'd2))) { 1'b1 } };
        if (y !== 64'hffff_ffff_ffff_ffff) $display("FAIL pow constant inexact y=%h", y);
        else $display("PASS pow constant inexact fallback");
        $finish;
    end
endmodule
