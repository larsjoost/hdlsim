`timescale 1ns/1ps
module aot_divzero_output;
    reg [7:0] a;
    reg [7:0] b;
    reg [7:0] y;
    initial begin
        a = 8'h12;
        b = 8'h03;
        y = a / b;
        $display("before y=%h", y);
        b = 8'h00;
        y = a / b;
        $display("FAIL output continued");
    end
endmodule
