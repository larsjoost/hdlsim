`timescale 1ns/1ps
module bitwise_and_mixed;
    reg [3:0] vec;
    reg [7:0] y;
    initial begin
        vec = 4'b1010;
        y = vec[3:0] & 8'hff;
        $display("y=%h", y);
        $finish;
    end
endmodule
