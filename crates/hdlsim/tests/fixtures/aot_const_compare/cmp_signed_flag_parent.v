`timescale 1ns/1ps
module cmp_signed_flag_parent;
    reg [63:0] y;
    initial begin
        y = {((($signed(4'hf) < $signed(4'd1)) + 4'd0)){1'b1}};
        if (y !== 64'h7fff) $display("FAIL cmp signed flag parent y=%h", y);
        else $display("PASS cmp signed flag parent");
        $finish;
    end
endmodule
