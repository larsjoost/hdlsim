`timescale 1ns/1ps
module red_nand_count;
    reg [7:0] y;
    initial begin
        y = {((~&4'b0111) + 4'd1){1'b1}};
        if (y !== 8'h03) $display("FAIL red nand count y=%h", y);
        else $display("PASS red nand count");
        $finish;
    end
endmodule
