`timescale 1ns/1ps
module signed_mul_count;
    reg [31:0] y;
    initial begin
        y = { ($signed(2'h3) * 2'd2) { 1'b1 } };
        if (y !== 32'h3fff_ffff) $display("FAIL signed mul count %h", y);
        else $display("PASS signed mul count");
        $finish;
    end
endmodule
