`timescale 1ns/1ps
module cont_sel_write_partial;
    wire [3:0] w;
    wire [3:0] y;
    assign w[5:2] = 4'b0100;
    assign y = w & 4'b1100;
    initial begin
        #1;
        if (y !== 4'h0) $display("FAIL cont sel write partial y=%h", y);
        else $display("PASS cont sel write partial");
        $finish;
    end
endmodule
