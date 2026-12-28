`timescale 1ns/1ps
module sar_count;
    reg [15:0] y;
    initial begin
        y = {($signed(4'b1000) >>> 4'd1){1'b1}};
        if (y !== 16'h0fff) $display("FAIL sar count y=%h", y);
        else $display("PASS sar count");
        $finish;
    end
endmodule
