`timescale 1ns/1ps
module pow_constant_nested;
    reg [8:0] y;
    initial begin
        y = { (1 + (2 ** 3)) { 1'b1 } };
        if (y !== 9'h1ff) $display("FAIL pow constant nested y=%h", y);
        else $display("PASS pow constant nested fallback");
        $finish;
    end
endmodule
