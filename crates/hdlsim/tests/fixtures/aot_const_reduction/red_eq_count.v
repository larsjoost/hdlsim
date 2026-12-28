`timescale 1ns/1ps
module red_eq_count;
    reg [7:0] y;
    initial begin
        y = {((&4'b1111) == 1'b1){1'b1}};
        if (y !== 8'h01) $display("FAIL red eq count y=%h", y);
        else $display("PASS red eq count");
        $finish;
    end
endmodule
