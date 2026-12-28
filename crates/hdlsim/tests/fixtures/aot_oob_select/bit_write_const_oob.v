`timescale 1ns/1ps
module bit_write_const_oob;
    reg [63:0] vec;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        vec[7'd100] = 1'b1;
        if (vec !== 64'h0123_4567_89ab_cdef) $display("FAIL bit write const oob vec=%h", vec);
        else $display("PASS bit write const oob");
        $finish;
    end
endmodule
