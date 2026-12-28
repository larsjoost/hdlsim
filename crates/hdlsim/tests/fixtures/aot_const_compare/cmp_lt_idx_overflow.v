`timescale 1ns/1ps
module cmp_lt_idx_overflow;
    reg [63:0] vec;
    reg b;
    initial begin
        vec = 64'h0123_4567_89ab_cde0;
        b = vec[((4'd15 + 4'd2) < 4'd3) + 4'd15];
        if (b !== 1'b0) $display("FAIL cmp lt idx b=%b", b);
        else $display("PASS cmp lt idx");
        $finish;
    end
endmodule
