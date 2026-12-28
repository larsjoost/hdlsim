`timescale 1ns/1ps
module aot_pca_overlay;
    reg [7:0] a;
    reg [7:0] b;
    reg [7:0] y;
    initial begin
        a = 8'h0f; b = 8'hf0; y = 8'h00;
        assign y = a & b;
        #1;
        if (y !== 8'h00) $fatal("FAIL pca overlay drive");
        a = 8'hff;
        #1;
        if (y !== 8'hf0) $fatal("FAIL pca overlay reevaluate");
        deassign y;
        a = 8'h00;
        #1;
        if (y !== 8'hf0) $fatal("FAIL pca overlay hold");
        $display("PASS pca overlay");
        $finish;
    end
endmodule
