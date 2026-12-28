`timescale 1ns/1ps
module bit_write_dynamic_inrange;
    reg [63:0] vec;
    reg [6:0] idx;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        idx = 7'd4;
        vec[idx] = 1'b1;
        if (vec !== 64'h0123_4567_89ab_cdff) $display("FAIL bit write dynamic inrange vec=%h", vec);
        else $display("PASS bit write dynamic inrange");
        $finish;
    end
endmodule
