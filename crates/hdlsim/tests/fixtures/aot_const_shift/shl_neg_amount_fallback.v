`timescale 1ns/1ps
module shl_neg_amount_fallback;
    reg [15:0] y;
    initial begin
        y = 16'h0001 << $signed(4'b1111);
        if (y !== 16'h0000) $display("FAIL shl neg amount fallback y=%h", y);
        else $display("PASS shl neg amount fallback");
        $finish;
    end
endmodule
