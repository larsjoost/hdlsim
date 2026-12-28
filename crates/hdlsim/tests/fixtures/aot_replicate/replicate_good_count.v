`timescale 1ns/1ps
module replicate_good_count;
    reg [15:0] y;
    initial begin
        y = { (4'd2 + 4'd3) { 2'b01 } };
        if (y !== 16'h0155) $display("FAIL replicate good count y=%h", y);
        else $display("PASS replicate good count");
        $finish;
    end
endmodule
