`timescale 1ns/1ps
module aot_pca_feedback_fallback;
    reg [1:0] y = 2'd0;
    reg [1:0] d = 2'd0;
    always @(y) d = y;
    initial begin
        d = 2'd1;
        #1 assign y = d;
        #1 if (y !== 2'd1) $fatal("FAIL pca feedback drive");
        deassign y;
        d = 2'd2;
        #1 if (y !== 2'd1) $fatal("FAIL pca feedback hold");
        $display("PASS pca feedback fallback");
        $finish;
    end
endmodule
