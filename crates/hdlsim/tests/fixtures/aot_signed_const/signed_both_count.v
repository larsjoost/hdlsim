`timescale 1ns/1ps
module signed_both_count;
    reg [63:0] y;
    initial begin
        y = { ($signed(4'hf) - $signed(6'd1)) { 1'b1 } };
        if (y !== 64'h3fff_ffff_ffff_ffff) $display("FAIL signed both count %h", y);
        else $display("PASS signed both count");
        $finish;
    end
endmodule
