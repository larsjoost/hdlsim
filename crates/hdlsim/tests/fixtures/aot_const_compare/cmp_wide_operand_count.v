`timescale 1ns/1ps
module cmp_wide_operand_count;
    reg [7:0] y;
    initial begin
        y = {(65'd1 < 65'd2){1'b1}};
        if (y !== 8'h01) $display("FAIL cmp wide operand count y=%h", y);
        else $display("PASS cmp wide operand count");
        $finish;
    end
endmodule
