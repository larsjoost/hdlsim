`timescale 1ns/1ps
module cont_sel_write_huge;
    wire [3:0] w;
    wire [3:0] y;
    assign w[200:0] = 9'h1ff;
    assign y = w & 4'b1111;
    initial begin
        #1;
        if (y !== 4'hf) $display("FAIL cont sel write huge y=%h", y);
        else $display("PASS cont sel write huge");
        $finish;
    end
endmodule
