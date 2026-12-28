`timescale 1ns/1ps
module cmp_reduction_idx;
    reg [63:0] vec;
    reg b;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        b = vec[(&4'b1010) + 4'd15];
        if (b !== 1'b1) $display("FAIL cmp reduction idx b=%b", b);
        else $display("PASS cmp reduction idx");
        $finish;
    end
endmodule
