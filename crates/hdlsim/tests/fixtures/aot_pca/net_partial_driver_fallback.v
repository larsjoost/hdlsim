`timescale 1ns/1ps
module aot_pca_net_partial_driver_fallback;
    reg [7:0] a = 8'h00;
    wire [7:0] y = 8'hff;
    assign y[3:0] = a[3:0];
    assign y[7:4] = 4'h5;
    initial begin
        #1;
        if (y !== 8'h50) $fatal("FAIL pca net partial initial");
        a = 8'h11;
        assign y = 8'haa;
        #1;
        if (y !== 8'haa) $fatal("FAIL pca net partial drive");
        a = 8'h22;
        #1;
        if (y !== 8'haa) $fatal("FAIL pca net partial active input");
        deassign y;
        #1;
        if (y !== 8'haa) $fatal("FAIL pca net partial hold");
        a = 8'h33;
        #1;
        if (y !== 8'ha3) $fatal("FAIL pca net partial resume");
        #1;
        if (y !== 8'ha3) $fatal("FAIL pca net partial stable");
        $display("PASS pca net partial driver fallback");
        $finish;
    end
endmodule
