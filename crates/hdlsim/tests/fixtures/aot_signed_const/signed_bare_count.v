`timescale 1ns/1ps
module signed_bare_count;
    reg [15:0] y;
    initial begin
        y = { $signed(4'hf) { 1'b1 } };
        if (y !== 16'h7fff) $display("FAIL signed bare count %h", y);
        else $display("PASS signed bare count");
        $finish;
    end
endmodule
