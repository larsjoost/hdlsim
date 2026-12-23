`timescale 1ns/1ps
module aot_pca_multi_fallback;
    reg y = 1'b0;
    reg d = 1'b0;
    always @(d) y = d;
    initial begin
        #1;
        assign y = 1'b1;
        #1;
        d = 1'b1;
        #1;
        d = 1'b0;
        #1;
        if (y !== 1'b1) $fatal("FAIL pca multi override");
        deassign y;
        #1;
        if (y !== 1'b1) $fatal("FAIL pca multi hold");
        d = 1'b1;
        #1;
        d = 1'b0;
        #1;
        if (y !== 1'b0) $fatal("FAIL pca multi released");
        $display("PASS pca multi fallback");
        $finish;
    end
endmodule
