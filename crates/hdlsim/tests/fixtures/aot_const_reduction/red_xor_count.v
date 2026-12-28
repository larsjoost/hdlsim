`timescale 1ns/1ps
module red_xor_count;
    reg [7:0] y;
    initial begin
        y = {((^4'b1011) + 4'd1){1'b1}};
        if (y !== 8'h03) $display("FAIL red xor count y=%h", y);
        else $display("PASS red xor count");
        $finish;
    end
endmodule
