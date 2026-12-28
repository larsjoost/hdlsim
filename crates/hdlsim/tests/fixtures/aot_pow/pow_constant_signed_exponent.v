`timescale 1ns/1ps
module pow_constant_signed_exponent_fallback;
    reg [63:0] y;
    initial begin
        y = { ($signed(4'h2) ** $signed(6'd3)) { 1'b1 } };
        if (y !== 64'hff) $display("FAIL signed exponent count %h", y);
        else $display("PASS pow constant signed exponent fallback");
        $finish;
    end
endmodule
