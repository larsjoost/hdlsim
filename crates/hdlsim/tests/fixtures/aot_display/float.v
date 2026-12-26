`timescale 1ns/1ps
module aot_display_float;
    reg [7:0] a = 8'hff;
    reg signed [7:0] s = -2;
    reg [64:0] wide = 65'h10000000000000005;
    real r = 1.5;
    initial begin
        #1;
        $display("fixed=%f unsigned=%f signed=%f wide=%f expr=%f exp=%e general=%g", r, a, s, wide, r * 2.0, r, r);
        $display("PASS display float");
        $finish;
    end
endmodule
