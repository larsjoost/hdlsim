`timescale 1ns/1ps
module signed_neg_count;
    reg [7:0] y;
    initial begin
        y = { (-$signed(4'hf)) { 1'b1 } };
        if (y !== 8'h01) $display("FAIL signed neg count %h", y);
        else $display("PASS signed neg count");
        $finish;
    end
endmodule
