`timescale 1ns/1ps
module red_nor_count;
    reg [7:0] y;
    initial begin
        y = {((~|4'b0000) + 4'd1){1'b1}};
        if (y !== 8'h03) $display("FAIL red nor count y=%h", y);
        else $display("PASS red nor count");
        $finish;
    end
endmodule
