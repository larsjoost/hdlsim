`timescale 1ns/1ps
module signed_mixed_bitwise_count;
    reg [7:0] y;
    initial begin
        y = { ($signed(4'hf) & 6'h3) { 1'b1 } };
        if (y !== 8'h07) $display("FAIL signed mixed bitwise count %h", y);
        else $display("PASS signed mixed bitwise count");
        $finish;
    end
endmodule
