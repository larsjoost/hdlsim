`timescale 1ns/1ps
module bitwise_and_mixed_right;
    reg [7:0] y;
    initial begin
        y = 8'hff & 4'h5;
        $display("y=%h", y);
        $finish;
    end
endmodule
