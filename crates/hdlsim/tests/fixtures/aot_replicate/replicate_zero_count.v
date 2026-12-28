`timescale 1ns/1ps
module replicate_zero_count;
    reg [7:0] y;
    initial begin
        y = { (4'd1 - 4'd1) { 1'b1 } };
        $display("PASS replicate zero count y=%h", y);
        $finish;
    end
endmodule
