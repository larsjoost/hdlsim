`timescale 1ns/1ps
module replicate_divrem_count;
    reg [7:0] y0;
    reg [7:0] y1;
    initial begin
        y0 = { (4'd6 / 4'd3) { 1'b1 } };
        y1 = { (4'd7 % 4'd4) { 1'b1 } };
        if (y0 !== 8'h03) $display("FAIL replicate div count y0=%h", y0);
        else if (y1 !== 8'h07) $display("FAIL replicate mod count y1=%h", y1);
        else $display("PASS replicate divrem count");
        $finish;
    end
endmodule
