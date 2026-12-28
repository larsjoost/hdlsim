`timescale 1ns/1ps
module aot_pca_net_partial_driver_fallback;
    reg [7:0] a;
    wire [7:0] y;
    assign y[3:0] = a[3:0];
    assign y[7:4] = 4'h5;
    initial begin
        a = 8'h11;
        assign y = 8'haa;
        #1;
        if (y !== 8'haa) $fatal("FAIL pca net partial drive");
        deassign y;
        #1;
        if (y !== 8'haa) $fatal("FAIL pca net partial hold");
        $display("PASS pca net partial driver fallback");
        $finish;
    end
endmodule
