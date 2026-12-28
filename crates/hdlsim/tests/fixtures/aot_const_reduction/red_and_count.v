`timescale 1ns/1ps
module red_and_count;
    reg [7:0] y;
    initial begin
        y = {((&4'b1111) + 4'd2){1'b1}};
        if (y !== 8'h07) $display("FAIL red and count y=%h", y);
        else $display("PASS red and count");
        $finish;
    end
endmodule
