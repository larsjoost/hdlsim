`timescale 1ns/1ps
module signed_sub_count;
    reg [63:0] y;
    initial begin
        y = { ($signed(4'hf) - 6'd1) { 1'b1 } };
        if (y !== 64'h3fff_ffff_ffff_ffff) $display("FAIL signed sub count %h", y);
        else $display("PASS signed sub count");
        $finish;
    end
endmodule
