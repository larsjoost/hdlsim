`timescale 1ns/1ps
module cmp_signed_eq_count;
    reg [63:0] y;
    initial begin
        y = {(($signed(4'hf) == $signed(4'hf)) + 4'd0){1'b1}};
        if (y !== 64'h7fff) $display("FAIL cmp signed eq count y=%h", y);
        else $display("PASS cmp signed eq count");
        $finish;
    end
endmodule
