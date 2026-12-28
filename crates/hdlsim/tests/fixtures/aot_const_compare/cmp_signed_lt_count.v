`timescale 1ns/1ps
module cmp_signed_lt_count;
    reg [7:0] y;
    initial begin
        y = {($signed(4'hf) < $signed(4'd1)){1'b1}};
        if (y !== 8'h01) $display("FAIL cmp signed lt count y=%h", y);
        else $display("PASS cmp signed lt count");
        $finish;
    end
endmodule
