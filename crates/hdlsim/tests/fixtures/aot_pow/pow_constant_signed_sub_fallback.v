`timescale 1ns/1ps
module pow_constant_signed_sub_fallback;
    reg [63:0] y;
    initial begin
        y = { ($signed(4'hf) - 6'd1) { 1'b1 } };
        if (y !== 64'h3fff_ffff_ffff_ffff) $display("FAIL signed sub count %h", y);
        else $display("PASS pow constant signed sub fallback");
        $finish;
    end
endmodule
