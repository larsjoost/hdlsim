`timescale 1ns/1ps
module cmp_ne_bound_overflow;
    reg [63:0] vec;
    reg [3:0] y;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        y = vec[(((4'd15 + 4'd2) != 4'd3) + 4'd15) +: 4];
        if (y !== 4'hf) $display("FAIL cmp ne bound y=%h", y);
        else $display("PASS cmp ne bound");
        $finish;
    end
endmodule
