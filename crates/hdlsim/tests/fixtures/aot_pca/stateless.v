`timescale 1ns/1ps
module aot_pca_stateless;
    reg y = 1'b0;
    reg enable = 1'b0;
    always @(enable) begin
        if (enable) assign y = 1'b1;
        else deassign y;
    end
    initial begin
        #1;
        enable = 1'b1;
        #1;
        if (y !== 1'b1) $fatal("FAIL pca stateless drive");
        enable = 1'b0;
        #1;
        if (y !== 1'b1) $fatal("FAIL pca stateless hold");
        enable = 1'b1;
        #1;
        if (y !== 1'b1) $fatal("FAIL pca stateless reassign");
        $display("PASS pca stateless");
        $finish;
    end
endmodule
