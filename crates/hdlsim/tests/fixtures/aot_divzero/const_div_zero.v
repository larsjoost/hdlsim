`timescale 1ns/1ps
module aot_divzero_const;
    reg [7:0] y;
    initial begin
        y = 8'h12 / 8'h00;
        $display("FAIL const continued y=%h", y);
    end
endmodule
