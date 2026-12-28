`timescale 1ns/1ps
module shl_count;
    reg [7:0] y;
    initial begin
        y = {(8'h01 << 4'd2){1'b1}};
        if (y !== 8'h0f) $display("FAIL shl count y=%h", y);
        else $display("PASS shl count");
        $finish;
    end
endmodule
