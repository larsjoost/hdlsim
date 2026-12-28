`timescale 1ns/1ps
module signed_zero_count;
    reg [63:0] y;
    initial begin
        y = { ($signed(4'hf) + 6'd1) { 1'b1 } };
        if (y !== 64'hxxxx_xxxx_xxxx_xxxx) $display("FAIL signed zero count %h", y);
        else $display("PASS signed zero count");
        $finish;
    end
endmodule
