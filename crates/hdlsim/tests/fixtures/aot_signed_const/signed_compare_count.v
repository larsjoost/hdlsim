`timescale 1ns/1ps
module signed_compare_count;
    reg [7:0] y;
    initial begin
        y = { ($signed(4'hf) < 6'd1) { 1'b1 } };
        if (y !== 8'h01) $display("FAIL signed compare count %h", y);
        else $display("PASS signed compare count");
        $finish;
    end
endmodule
