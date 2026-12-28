`timescale 1ns/1ps
module sel_write_partial_oob;
    reg [63:0] vec;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        vec[7'd62 +: 4] = 4'hf;
        if (vec !== 64'hc123_4567_89ab_cdef) $display("FAIL sel write partial oob vec=%h", vec);
        else $display("PASS sel write partial oob");
        $finish;
    end
endmodule
