`timescale 1ns/1ps
module bitwise_same_width;
    reg [3:0] a;
    reg [3:0] b;
    reg [3:0] y;
    initial begin
        a = 4'h5;
        b = 4'hf;
        y = a & b;
        if (y !== 4'h5) $display("FAIL bitwise same width and y=%h", y);
        y = a | 4'h3;
        if (y !== 4'h7) $display("FAIL bitwise same width or y=%h", y);
        y = a ^ b;
        if (y !== 4'ha) $display("FAIL bitwise same width xor y=%h", y);
        $display("PASS bitwise same width");
        $finish;
    end
endmodule
