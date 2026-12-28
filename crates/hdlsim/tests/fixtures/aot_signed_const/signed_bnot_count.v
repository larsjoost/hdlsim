`timescale 1ns/1ps
module signed_bnot_count;
    reg [15:0] y;
    initial begin
        y = { (~$signed(4'h0)) { 1'b1 } };
        if (y !== 16'h7fff) $display("FAIL signed bnot count %h", y);
        else $display("PASS signed bnot count");
        $finish;
    end
endmodule
