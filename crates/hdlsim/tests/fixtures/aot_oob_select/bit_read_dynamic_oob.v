`timescale 1ns/1ps
module bit_read_dynamic_oob;
    reg [63:0] vec;
    reg [6:0] idx;
    reg b;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        idx = 7'd65;
        b = vec[idx];
        $display("b=%b", b);
        $finish;
    end
endmodule
