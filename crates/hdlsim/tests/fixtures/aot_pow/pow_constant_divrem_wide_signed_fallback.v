`timescale 1ns/1ps
module pow_constant_divrem_wide_signed_fallback;
    reg [7:0] y;
    initial begin
        y = { (4'd2 ** ($signed(65'd6) / 4'd3)) { 1'b1 } };
        if (y !== 8'h0f) $display("FAIL pow constant wide signed div y=%h", y);
        else $display("PASS pow constant divrem wide signed fallback");
        $finish;
    end
endmodule
