`timescale 1ns/1ps
module aot_pca_const_blocked;
    reg [7:0] y;
    initial begin
        y = 8'h00;
        assign y = 8'h5a;
        #1;
        y = 8'h11;
        #1;
        if (y !== 8'h5a) $fatal("FAIL pca const blocked");
        deassign y;
        #1;
        if (y !== 8'h5a) $fatal("FAIL pca const blocked hold");
        $display("PASS pca const blocked");
        $finish;
    end
endmodule
