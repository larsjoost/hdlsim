`timescale 1ns/1ps
module sel_read_full_oob;
    reg [63:0] vec;
    reg [3:0] y;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        y = vec[7'd100 +: 4];
        if (y !== 4'h0) $display("FAIL sel read full oob y=%h", y);
        else $display("PASS sel read full oob");
        $finish;
    end
endmodule
