`timescale 1ns/1ps
module pow_constant_signed_nested;
    reg [127:0] y;
    reg [127:0] expected;
    initial begin
        y = { (($signed(4'hf) + 6'd0) ** 6'd1) { 2'b01 } };
        expected = { 63 { 2'b01 } };
        if (y !== expected) $display("FAIL pow constant signed nested y=%h", y);
        else $display("PASS pow constant signed nested fallback");
        $finish;
    end
endmodule
