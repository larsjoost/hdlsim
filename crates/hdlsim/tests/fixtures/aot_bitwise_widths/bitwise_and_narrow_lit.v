`timescale 1ns/1ps
module bitwise_and_narrow_lit;
    reg [3:0] a;
    reg [7:0] y;
    initial begin
        a = 4'h5;
        y = a & 8'h01;
        $display("y=%h", y);
        $finish;
    end
endmodule
