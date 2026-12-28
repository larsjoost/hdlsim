`timescale 1ns/1ps
module replicate_overflow_count;
    reg [7:0] y;
    initial begin
        y = { (4'd15 + 4'd1) { 1'b1 } };
        $display("PASS replicate overflow count y=%h", y);
        $finish;
    end
endmodule
