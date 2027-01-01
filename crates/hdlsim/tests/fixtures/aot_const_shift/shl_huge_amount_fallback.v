`timescale 1ns/1ps
module shl_huge_amount_fallback;
    reg [7:0] y;
    reg [15:0] nested;
    initial begin
        y = $signed(8'h01) << 33'd4294967297;
        if (y !== 8'h02) $display("FAIL shl huge amount fallback y=%h", y);
        else $display("PASS shl huge amount fallback");
        nested = ($signed(8'hff) << 33'd4294967296) + 16'h0001;
        if (nested !== 16'h0000) $display("FAIL shl huge amount nested %h", nested);
        else $display("PASS shl huge amount nested");
        $finish;
    end
endmodule
