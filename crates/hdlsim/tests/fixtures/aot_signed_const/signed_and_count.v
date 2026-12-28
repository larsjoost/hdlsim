`timescale 1ns/1ps
module signed_and_count;
    reg [7:0] y;
    initial begin
        y = { ($signed(4'hf) & 4'h3) { 1'b1 } };
        if (y !== 8'h07) $display("FAIL signed and count %h", y);
        else $display("PASS signed and count");
        $finish;
    end
endmodule
