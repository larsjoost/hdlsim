`timescale 1ns/1ps
module not_reduction_count;
    reg [7:0] y;
    initial begin
        y = {(!(&4'b1010)){1'b1}};
        if (y !== 8'h01) $display("FAIL not reduction count y=%h", y);
        else $display("PASS not reduction count");
        $finish;
    end
endmodule
