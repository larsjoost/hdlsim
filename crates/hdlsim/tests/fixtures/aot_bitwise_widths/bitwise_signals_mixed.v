`timescale 1ns/1ps
module bitwise_signals_mixed;
    reg [3:0] a;
    reg [7:0] b;
    reg [7:0] y;
    initial begin
        a = 4'h5;
        b = 8'hff;
        y = a & b;
        $display("y=%h", y);
        $finish;
    end
endmodule
