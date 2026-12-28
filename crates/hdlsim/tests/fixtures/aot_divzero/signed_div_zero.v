`timescale 1ns/1ps
module aot_divzero_signed;
    reg signed [7:0] a;
    reg signed [7:0] b;
    reg signed [7:0] y;
    initial begin
        a = 8'sd18;
        b = 8'sd0;
        y = a / b;
        $display("FAIL signed div continued y=%h", y);
    end
endmodule
