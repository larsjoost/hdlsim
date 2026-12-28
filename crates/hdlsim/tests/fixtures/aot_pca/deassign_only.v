`timescale 1ns/1ps
module aot_pca_deassign_only;
    reg [7:0] y;
    initial begin
        y = 8'h55;
        deassign y;
        #1;
        if (y !== 8'h55) $fatal("FAIL pca deassign only");
        $display("PASS pca deassign only");
        $finish;
    end
endmodule
