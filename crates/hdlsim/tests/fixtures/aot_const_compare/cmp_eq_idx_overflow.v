`timescale 1ns/1ps
module cmp_eq_idx_overflow;
    reg [63:0] vec;
    reg b;
    initial begin
        vec = 64'h0123_4567_89ab_cde0;
        b = vec[((4'd15 + 4'd2) == 4'd1) + 4'd15];
        if (b !== 1'b0) $display("FAIL cmp eq idx b=%b", b);
        else $display("PASS cmp eq idx");
        $finish;
    end
endmodule
