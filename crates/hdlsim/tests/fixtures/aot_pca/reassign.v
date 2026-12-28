`timescale 1ns/1ps
module aot_pca_reassign;
    reg [7:0] a;
    reg [7:0] b;
    reg [7:0] y;
    initial begin
        a = 8'h0f; b = 8'hf0; y = 8'h00;
        assign y = a;
        #1;
        if (y !== 8'h0f) $fatal("FAIL pca reassign first");
        deassign y;
        assign y = b;
        #1;
        if (y !== 8'hf0) $fatal("FAIL pca reassign second");
        a = 8'haa; b = 8'hbb;
        #1;
        if (y !== 8'hbb) $fatal("FAIL pca reassign follow");
        $display("PASS pca reassign");
        $finish;
    end
endmodule
