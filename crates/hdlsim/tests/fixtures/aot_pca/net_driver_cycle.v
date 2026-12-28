`timescale 1ns/1ps
module aot_pca_net_driver_cycle;
    reg [7:0] a;
    wire [7:0] y;
    assign y = a;
    initial begin
        a = 8'h11;
        assign y = 8'haa;
        #1;
        if (y !== 8'haa) $fatal("FAIL pca net cycle drive");
        a = 8'h22;
        #1;
        if (y !== 8'haa) $fatal("FAIL pca net cycle overlay");
        deassign y;
        #1;
        if (y !== 8'haa) $fatal("FAIL pca net cycle hold");
        a = 8'h33;
        #1;
        if (y !== 8'h33) $fatal("FAIL pca net cycle resume");
        $display("PASS pca net driver cycle");
        $finish;
    end
endmodule
