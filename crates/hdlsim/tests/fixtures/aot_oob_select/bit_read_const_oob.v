`timescale 1ns/1ps
module bit_read_const_oob;
    reg [63:0] vec;
    reg b;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        b = vec[7'd100];
        $display("b=%b", b);
        $finish;
    end
endmodule
