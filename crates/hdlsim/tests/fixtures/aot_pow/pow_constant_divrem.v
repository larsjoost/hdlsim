`timescale 1ns/1ps
module pow_constant_divrem;
    reg [7:0] y;
    initial begin
        y = { (4'd2 ** (4'd6 / 4'd3)) { 1'b1 } };
        if (y !== 8'h0f) $display("FAIL pow constant div y=%h", y);
        y = { (4'd2 ** (4'd7 % 4'd4)) { 1'b1 } };
        if (y !== 8'hff) $display("FAIL pow constant mod y=%h", y);
        else $display("PASS pow constant divrem");
        $finish;
    end
endmodule
