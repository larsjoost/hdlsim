`timescale 1ns/1ps
module aot_pca_unknown_fallback;
    reg y = 1'b0;
    initial begin
        #1;
        assign y = 1'bx;
        #1;
        if (y !== 1'bx) $fatal("FAIL pca unknown drive");
        deassign y;
        $display("PASS pca unknown fallback");
        $finish;
    end
endmodule
