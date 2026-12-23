`timescale 1ns/1ps
module aot_pca_expr_unknown_fallback;
    reg [1:0] y = 2'd0;
    reg [1:0] d = 2'd1;
    initial begin
        #1 assign y = d & 2'b0x;
        #1 if (y !== 2'b0x) $fatal("FAIL pca expression unknown");
        deassign y;
        $display("PASS pca expression unknown fallback");
        $finish;
    end
endmodule
