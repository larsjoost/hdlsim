`timescale 1ns/1ps
module aot_pca_select_fallback;
    reg [1:0] y = 2'b00;
    initial begin
        #1;
        assign y[0] = 1'b1;
        #1;
        if (y !== 2'b01) $fatal("FAIL pca select drive");
        deassign y[0];
        $display("PASS pca select fallback");
        $finish;
    end
endmodule
