`timescale 1ns/1ps
module pow_constant;
    reg [7:0] y;
    initial begin
        y = { (2 ** 3) { 1'b1 } };
        if (y !== 8'hff) $display("FAIL pow constant y=%h", y);
        else $display("PASS pow constant fallback");
        $finish;
    end
endmodule
