`timescale 1ns/1ps
module shl_resize_amount_count;
    reg [7:0] y;
    initial begin
        y = {((($signed(8'h01) << 33'd4294967297) == 8'h02)){1'b1}};
        if (y !== 8'h01) $display("FAIL shl resize amount count y=%h", y);
        else $display("PASS shl resize amount count");
        $finish;
    end
endmodule
