`timescale 1ns/1ps
module shl_signed_amount_count;
    reg [7:0] y;
    initial begin
        y = {((16'h0001 << $signed(4'b1111)) == 16'h0000){1'b1}};
        if (y !== 8'h01) $display("FAIL shl signed amount count y=%h", y);
        else $display("PASS shl signed amount count");
        $finish;
    end
endmodule
