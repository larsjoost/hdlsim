`timescale 1ns/1ps
module shl_huge_amount_fallback;
    reg [7:0] y;
    initial begin
        y = $signed(8'h01) << 33'd4294967297;
        if (y !== 8'h02) $display("FAIL shl huge amount fallback y=%h", y);
        else $display("PASS shl huge amount fallback");
        $finish;
    end
endmodule
