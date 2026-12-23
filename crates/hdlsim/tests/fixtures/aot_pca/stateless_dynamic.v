`timescale 1ns/1ps
module aot_pca_stateless_dynamic;
    reg [1:0] y = 2'd0;
    reg [1:0] d = 2'd1;
    reg enable = 1'b0;
    always @(enable) begin
        if (enable) assign y = d;
        else deassign y;
    end
    initial begin
        #1 enable = 1'b1;
        #1 if (y !== 2'd1) $fatal("FAIL pca stateless dynamic drive");
        d = 2'd2;
        #1 if (y !== 2'd2) $fatal("FAIL pca stateless dynamic follow");
        enable = 1'b0;
        #1 if (y !== 2'd2) $fatal("FAIL pca stateless dynamic deassign");
        d = 2'd3;
        #1 if (y !== 2'd2) $fatal("FAIL pca stateless dynamic hold");
        enable = 1'b1;
        #1 if (y !== 2'd3) $fatal("FAIL pca stateless dynamic reactivate");
        $display("PASS pca stateless dynamic");
        $finish;
    end
endmodule
