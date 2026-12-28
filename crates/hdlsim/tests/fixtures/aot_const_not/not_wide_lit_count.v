`timescale 1ns/1ps
module not_wide_lit_count;
    reg [7:0] y;
    initial begin
        y = {(!(65'd0)){1'b1}};
        if (y !== 8'h01) $display("FAIL not wide lit count y=%h", y);
        else $display("PASS not wide lit count");
        $finish;
    end
endmodule
