`timescale 1ns/1ps
module replicate_mixed_width_count;
    reg [7:0] y;
    initial begin
        y = { (4'd1 | 8'd2) { 1'b1 } };
        $display("PASS replicate mixed width count y=%h", y);
        $finish;
    end
endmodule
