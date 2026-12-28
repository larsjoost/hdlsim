`timescale 1ns/1ps
module aot_pca_write_blocked;
    reg [7:0] a;
    reg [7:0] b;
    reg [7:0] y;
    initial begin
        a = 8'h0f; b = 8'hf0; y = 8'h00;
        assign y = a & b;
        #1;
        y = 8'h55;
        #1;
        if (y !== 8'h00) $fatal("FAIL pca write blocked");
        deassign y;
        #1;
        if (y !== 8'h00) $fatal("FAIL pca write blocked hold");
        $display("PASS pca write blocked");
        $finish;
    end
endmodule
