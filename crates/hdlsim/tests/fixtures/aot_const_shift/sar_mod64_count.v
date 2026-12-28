`timescale 1ns/1ps
module sar_mod64_count;
    reg [7:0] y;
    initial begin
        y = {((8'h80 >>> 7'd64) == 8'h80){1'b1}};
        if (y !== 8'h01) $display("FAIL sar mod64 count y=%h", y);
        else $display("PASS sar mod64 count");
        $finish;
    end
endmodule
