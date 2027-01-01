`timescale 1ns/1ps
module bitwise_xor_mixed;
    reg [7:0] y;
    reg [7:0] xnor;
    initial begin
        y = 4'h5 ^ 8'hff;
        xnor = 4'h5 ~^ 8'hff;
        $display("y=%h xnor=%h", y, xnor);
        $finish;
    end
endmodule
