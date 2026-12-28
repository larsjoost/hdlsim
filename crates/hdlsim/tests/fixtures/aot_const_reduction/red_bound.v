`timescale 1ns/1ps
module red_bound;
    reg [63:0] vec;
    reg [3:0] y;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        y = vec[(|4'b0001) +: 4];
        if (y !== 4'h7) $display("FAIL red bound y=%h", y);
        else $display("PASS red bound");
        $finish;
    end
endmodule
