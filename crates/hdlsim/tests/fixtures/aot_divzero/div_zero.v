`timescale 1ns/1ps
module aot_divzero_stop;
    reg [7:0] a;
    reg [7:0] b;
    reg [7:0] y;
    initial begin
        a = 8'h12;
        b = 8'h00;
        y = a / b;
        $display("FAIL div continued y=%h", y);
    end
endmodule
