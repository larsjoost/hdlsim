`timescale 1ns/1ps
module red_or_count;
    reg [7:0] y;
    initial begin
        y = {(|4'b1010){1'b1}};
        if (y !== 8'h01) $display("FAIL red or count y=%h", y);
        else $display("PASS red or count");
        $finish;
    end
endmodule
