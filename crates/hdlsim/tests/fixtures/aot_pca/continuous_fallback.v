`timescale 1ns/1ps
module aot_pca_continuous_fallback;
    reg [1:0] y = 2'd0;
    reg [1:0] src = 2'd0;
    wire [1:0] d;
    assign d = src;
    initial begin
        #1 assign y = d;
        src = 2'd1;
        #1 if (y !== 2'd1) $fatal("FAIL pca continuous fallback follow");
        deassign y;
        src = 2'd2;
        #1 if (y !== 2'd1) $fatal("FAIL pca continuous fallback hold");
        $display("PASS pca continuous fallback");
        $finish;
    end
endmodule
