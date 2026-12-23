`timescale 1ns/1ps
module aot_pca_dynamic_fallback;
    reg y = 1'b0;
    reg d = 1'b0;
    initial begin
        #1;
        assign y = d;
        d = 1'b1;
        #1;
        if (y !== 1'b1) $fatal("FAIL pca dynamic follow");
        deassign y;
        d = 1'b0;
        #1;
        if (y !== 1'b1) $fatal("FAIL pca dynamic hold");
        $display("PASS pca dynamic fallback");
        $finish;
    end
endmodule
