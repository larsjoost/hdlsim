`timescale 1ns/1ps
module not_wide_add_idx;
    reg [63:0] vec;
    reg b;
    initial begin
        vec = 64'h0000_0000_0000_0002;
        b = vec[!(65'h1FFFFFFFFFFFFFFFF + 65'd1)];
        if (b !== 1'b1) $display("FAIL not wide add idx b=%b", b);
        else $display("PASS not wide add idx");
        $finish;
    end
endmodule
