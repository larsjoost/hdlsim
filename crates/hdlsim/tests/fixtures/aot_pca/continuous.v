`timescale 1ns/1ps
module aot_pca_continuous;
    reg [1:0] y = 2'd0;
    reg [1:0] d = 2'd0;
    wire [1:0] x;
    assign x = y + 2'd1;
    initial begin
        #1 assign y = d;
        d = 2'd1;
        #1 if (y !== 2'd1 || x !== 2'd2) $fatal("FAIL pca continuous initial");
        d = 2'd2;
        #1 if (y !== 2'd2 || x !== 2'd3) $fatal("FAIL pca continuous follow");
        deassign y;
        #1 d = 2'd3;
        #1 if (y !== 2'd2 || x !== 2'd3) $fatal("FAIL pca continuous hold");
        $display("PASS pca continuous");
        $finish;
    end
endmodule
