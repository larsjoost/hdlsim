`timescale 1ns/1ps
module cont_sel_write_reversed;
    wire [3:0] w;
    wire [3:0] y;
    assign w[0:3] = 4'b0101;
    assign y = w & 4'b0001;
    initial begin
        #1;
        if (y !== 4'h1) $display("FAIL cont sel write reversed y=%h", y);
        else $display("PASS cont sel write reversed");
        $finish;
    end
endmodule
