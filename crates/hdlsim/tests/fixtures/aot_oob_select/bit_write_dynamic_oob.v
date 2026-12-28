`timescale 1ns/1ps
module bit_write_dynamic_oob;
    reg [63:0] vec;
    reg [6:0] idx;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        idx = 7'd100;
        vec[idx] = 1'b1;
        if (vec !== 64'h0123_4567_89ab_cdef) $display("FAIL bit write dynamic oob vec=%h", vec);
        else $display("PASS bit write dynamic oob");
        $finish;
    end
endmodule
