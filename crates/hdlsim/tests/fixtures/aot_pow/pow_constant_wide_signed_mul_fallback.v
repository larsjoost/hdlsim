`timescale 1ns/1ps
module pow_constant_wide_signed_mul_fallback;
    reg [7:0] y;
    initial begin
        y = { (4'd2 ** ($signed(40'd3) * $signed(40'd2))) { 1'b1 } };
        if (y !== 8'hff) $display("FAIL pow constant wide signed mul y=%h", y);
        else $display("PASS pow constant wide signed mul fallback");
        $finish;
    end
endmodule
