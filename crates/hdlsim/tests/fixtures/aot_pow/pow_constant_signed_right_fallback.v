`timescale 1ns/1ps
module pow_constant_signed_right_fallback;
    reg [63:0] y;
    initial begin
        y = { (4'hf ** $signed(6'd2)) { 1'b1 } };
        if (y !== 64'h1_ffff_ffff) $display("FAIL signed right count %h", y);
        else $display("PASS pow constant signed right fallback");
        $finish;
    end
endmodule
