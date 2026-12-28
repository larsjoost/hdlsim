`timescale 1ns/1ps
module shl_signed_amount_pos;
    reg [15:0] y;
    initial begin
        y = 16'h0001 << $signed(4'b0011);
        if (y !== 16'h0008) $display("FAIL shl signed amount pos y=%h", y);
        else $display("PASS shl signed amount pos");
        $finish;
    end
endmodule
