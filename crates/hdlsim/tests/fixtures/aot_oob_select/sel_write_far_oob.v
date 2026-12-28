`timescale 1ns/1ps
module sel_write_far_oob;
    reg [63:0] vec;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        vec[8'd200 +: 4] = 4'hf;
        if (vec !== 64'h0123_4567_89ab_cdef) $display("FAIL sel write far oob vec=%h", vec);
        else $display("PASS sel write far oob");
        $finish;
    end
endmodule
