`timescale 1ns/1ps
module aot_pca_nba_blocked;
    reg [7:0] a;
    reg [7:0] y;
    initial begin
        a = 8'h0f; y = 8'h00;
        assign y = a;
        #1 y <= 8'h55;
        #1;
        if (y !== 8'h0f) $fatal("FAIL pca nba blocked");
        deassign y;
        #1;
        if (y !== 8'h0f) $fatal("FAIL pca nba blocked hold");
        $display("PASS pca nba blocked");
        $finish;
    end
endmodule
