`timescale 1ns/1ps
module not_lit_idx;
    reg [63:0] vec;
    reg b0;
    reg b1;
    initial begin
        vec = 64'h0000_0000_0000_0002;
        b0 = vec[!4'd0];
        b1 = vec[!4'd1];
        if (b0 !== 1'b1 || b1 !== 1'b0) $display("FAIL not lit idx b0=%b b1=%b", b0, b1);
        else $display("PASS not lit idx");
        $finish;
    end
endmodule
