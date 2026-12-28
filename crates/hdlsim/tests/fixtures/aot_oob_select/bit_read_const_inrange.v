`timescale 1ns/1ps
module bit_read_const_inrange;
    reg [63:0] vec;
    reg b;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        b = vec[7'd5];
        if (b !== 1'b1) $display("FAIL bit read const inrange b=%b", b);
        else $display("PASS bit read const inrange");
        $finish;
    end
endmodule
