`timescale 1ns/1ps
module sel_read_full_oob_msb;
    reg [63:0] vec;
    reg [3:0] y;
    initial begin
        vec = 64'h8123_4567_89ab_cdef;
        y = vec[7'd100 +: 4];
        if (y !== 4'h1) $display("FAIL sel read full oob msb y=%h", y);
        else $display("PASS sel read full oob msb");
        $finish;
    end
endmodule
