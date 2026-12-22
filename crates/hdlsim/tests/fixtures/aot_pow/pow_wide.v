`timescale 1ns/1ps
module pow_wide;
    reg [64:0] a65;
    reg [64:0] y65;
    reg [127:0] a128;
    reg [127:0] y128;
    reg [31:0] b;
    reg [64:0] b65;
    reg signed [7:0] sb8;
    reg signed [7:0] se8;
    reg [7:0] errors = 0;
    initial begin
        a65 = 2; b = 1; y65 = a65 ** b;
        if (y65 !== 2) begin $display("FAIL pow wide basic %h", y65); errors = errors + 1; end
        a65 = 65'h10000000000000002; b = 1; y65 = a65 ** b;
        if (y65 !== 2) begin $display("FAIL pow wide high base %h", y65); errors = errors + 1; end
        a65 = 65'h0FFFFFFFFFFFFFFFE; b = 3; y65 = a65 ** b;
        if (y65 !== 65'h0FFFFFFFFFFFFFFF8) begin $display("FAIL pow wide negative bits %h", y65); errors = errors + 1; end
        sb8 = -2; b65 = 3; y65 = sb8 ** b65;
        if (y65 !== 65'h00000000000fa0bf8) begin $display("FAIL pow wide signed base %h", y65); errors = errors + 1; end
        a65 = 2; se8 = -1; y65 = a65 ** se8;
        if (y65 !== 0) begin $display("FAIL pow wide signed exponent %h", y65); errors = errors + 1; end
        a128 = 128'h80000000000000000000000000000002; b = 1; y128 = a128 ** b;
        if (y128 !== 2) begin $display("FAIL pow wide 128 base %h", y128); errors = errors + 1; end
        b = 0; y128 = a128 ** b;
        if (y128 !== 1) begin $display("FAIL pow wide zero exponent %h", y128); errors = errors + 1; end
        if (errors == 0) $display("PASS pow wide");
        else $display("FAIL pow wide count=%0d", errors);
        $finish;
    end
endmodule
