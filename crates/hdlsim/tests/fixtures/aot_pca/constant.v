`timescale 1ns/1ps
module aot_pca_constant;
    reg y = 1'b0;
    reg [3:0] nib = 4'h0;
    initial begin
        #1;
        assign y = 1'b1;
        assign nib = 4'hA;
        #1;
        if (y !== 1'b1 || nib !== 4'hA) $fatal("FAIL pca initial drive");
        deassign y;
        deassign nib;
        #1;
        if (y !== 1'b1 || nib !== 4'hA) $fatal("FAIL pca deassign hold");
        assign y = 1'b0;
        assign nib = 4'h5;
        #1;
        if (y !== 1'b0 || nib !== 4'h5) $fatal("FAIL pca replacement");
        deassign y;
        deassign nib;
        $display("PASS pca constant");
        $finish;
    end
endmodule
