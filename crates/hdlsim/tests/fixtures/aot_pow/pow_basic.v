`timescale 1ns/1ps
module pow_basic;
    reg [31:0] a;
    reg [31:0] b;
    reg [31:0] y0;
    reg [31:0] y1;
    reg [31:0] y2;
    reg [31:0] y3;
    reg [63:0] a64;
    reg [63:0] b64;
    reg [63:0] y64;
    initial begin
        a = 2; b = 3; y0 = a ** b;
        a = 2; b = 100; y1 = a ** b;
        a = 32'hfffffffe; b = 15; y2 = a ** b;
        a = 5; b = 0; y3 = a ** b;
        a64 = 2; b64 = 63; y64 = a64 ** b64;
        if (y0 !== 8) $display("FAIL pow basic y0=%h", y0);
        else if (y1 !== 0) $display("FAIL pow overflow y1=%h", y1);
        else if (y2 !== 32'hffff8000) $display("FAIL pow negative y2=%h", y2);
        else if (y3 !== 1) $display("FAIL pow zero y3=%h", y3);
        else if (y64 !== 64'h8000000000000000) $display("FAIL pow 64-bit y64=%h", y64);
        else $display("PASS pow");
        $finish;
    end
endmodule
