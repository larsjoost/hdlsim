`timescale 1ns/1ps
module bitwise_and_lit_mixed;
    reg [7:0] y;
    initial begin
        y = 4'h5 & 8'hff;
        $display("y=%h", y);
        $finish;
    end
endmodule
