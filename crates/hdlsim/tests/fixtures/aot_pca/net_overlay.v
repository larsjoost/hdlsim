`timescale 1ns/1ps
module aot_pca_net_overlay;
    reg [7:0] a;
    reg [7:0] b;
    wire [7:0] y;
    assign y = a;
    initial begin
        a = 8'h0f; b = 8'hf0;
        assign y = b;
        #1;
        if (y !== 8'hf0) $fatal("FAIL pca net overlay drive");
        deassign y;
        #1;
        if (y !== 8'hf0) $fatal("FAIL pca net overlay hold");
        $display("PASS pca net overlay");
        $finish;
    end
endmodule
