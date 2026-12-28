`timescale 1ns/1ps
module red_xnor_count;
    reg [7:0] y;
    initial begin
        y = {((~^4'b1011) + 4'd1){1'b1}};
        if (y !== 8'h01) $display("FAIL red xnor count y=%h", y);
        else $display("PASS red xnor count");
        $finish;
    end
endmodule
