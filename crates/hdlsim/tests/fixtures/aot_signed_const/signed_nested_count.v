`timescale 1ns/1ps
module signed_nested_count;
    reg [63:0] y;
    initial begin
        y = { (($signed(4'hf) - 6'd1) - $signed(2'd1)) { 1'b1 } };
        if (y !== 64'h1fff_ffff_ffff_ffff) $display("FAIL signed nested count %h", y);
        else $display("PASS signed nested count");
        $finish;
    end
endmodule
