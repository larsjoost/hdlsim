`timescale 1ns/1ps
module aot_pca_net_force_fallback;
    reg [7:0] a;
    wire [7:0] y;
    assign y = a;
    initial begin
        a = 8'h11;
        assign y = 8'haa;
        #1;
        deassign y;
        force y = 8'hbb;
        #1;
        if (y !== 8'hbb) $fatal("FAIL pca net force drive");
        release y;
        #1;
        if (y !== 8'hbb) $fatal("FAIL pca net force hold");
        $display("PASS pca net force fallback");
        $finish;
    end
endmodule
