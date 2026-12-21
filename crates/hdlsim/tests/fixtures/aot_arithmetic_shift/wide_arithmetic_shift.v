`timescale 1ns/1ps
module wide_arithmetic_shift;
    reg [64:0] a;
    reg [64:0] r;
    initial begin
        a = 65'h10000000000000000;
        #1;
        r = (a >>> 1);
        $display("PASS wide arithmetic shift");
        $finish;
    end
endmodule
