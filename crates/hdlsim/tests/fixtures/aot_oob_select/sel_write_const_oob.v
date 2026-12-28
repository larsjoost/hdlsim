`timescale 1ns/1ps
module sel_write_const_oob;
    reg [63:0] vec;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        vec[7'd100 +: 4] = 4'hf;
        if (vec !== 64'h0123_4567_89ab_cdef) $display("FAIL sel write const oob vec=%h", vec);
        else $display("PASS sel write const oob");
        $finish;
    end
endmodule
