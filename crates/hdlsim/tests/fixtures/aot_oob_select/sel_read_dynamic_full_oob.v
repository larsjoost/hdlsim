`timescale 1ns/1ps
module sel_read_dynamic_full_oob;
    reg [63:0] vec;
    reg [6:0] idx;
    reg [3:0] y;
    initial begin
        vec = 64'h8123_4567_89ab_cdef;
        idx = 7'd100;
        y = vec[idx +: 4];
        if (y !== 4'h1) $display("FAIL sel read dynamic full oob y=%h", y);
        else $display("PASS sel read dynamic full oob");
        $finish;
    end
endmodule
