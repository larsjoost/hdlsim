`timescale 1ns/1ps
module shl_index;
    reg [63:0] vec;
    reg b;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        b = vec[(8'h01 << 4'd2) + 4'd3];
        if (b !== 1'b1) $display("FAIL shl index b=%b", b);
        else $display("PASS shl index");
        $finish;
    end
endmodule
