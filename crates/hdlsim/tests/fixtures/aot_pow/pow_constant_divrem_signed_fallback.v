`timescale 1ns/1ps
module pow_constant_divrem_signed_fallback;
    reg [7:0] y;
    reg [3:0] d;
    initial begin
        d = 4'd3;
        y = { (4'd2 ** ($signed(4'd6) / d)) { 1'b1 } };
        if (y !== 8'h0f) $display("FAIL pow constant signed div y=%h", y);
        else $display("PASS pow constant divrem signed fallback");
        $finish;
    end
endmodule
