`timescale 1ns/1ps
module shr_count;
    reg [15:0] y;
    initial begin
        y = {(8'h80 >> 4'd3){1'b1}};
        if (y !== 16'hffff) $display("FAIL shr count y=%h", y);
        else $display("PASS shr count");
        $finish;
    end
endmodule
