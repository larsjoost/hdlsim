`timescale 1ns/1ps
module pow_constant_signed_neg_exponent_fallback;
    reg [7:0] y;
    initial begin
        y = { (6'd2 ** $signed(4'hf)) { 1'b1 } };
        $display("PASS pow constant signed neg exponent fallback y=%h", y);
        $finish;
    end
endmodule
