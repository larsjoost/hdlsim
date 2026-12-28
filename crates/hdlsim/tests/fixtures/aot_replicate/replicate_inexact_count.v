`timescale 1ns/1ps
module replicate_inexact_count;
    reg [7:0] y;
    initial begin
        y = { (4'd6 / 4'd3) { 1'b1 } };
        if (y !== 8'h03) $display("FAIL replicate inexact count y=%h", y);
        else $display("PASS replicate inexact count");
        $finish;
    end
endmodule
