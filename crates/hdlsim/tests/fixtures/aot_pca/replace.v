`timescale 1ns/1ps
module aot_pca_replace;
    reg [1:0] y = 2'd0;
    reg [1:0] a = 2'd1;
    reg [1:0] b = 2'd3;
    initial begin
        #1 assign y = a;
        #1 if (y !== 2'd1) $fatal("FAIL pca replace initial");
        a = 2'd2;
        #1 if (y !== 2'd2) $fatal("FAIL pca replace follow a");
        assign y = b;
        #1 if (y !== 2'd3) $fatal("FAIL pca replace follow b");
        a = 2'd0;
        #1 if (y !== 2'd3) $fatal("FAIL pca replace old active");
        deassign y;
        b = 2'd0;
        #1 if (y !== 2'd3) $fatal("FAIL pca replace hold");
        assign y = 2'd2;
        a = 2'd1;
        #1 if (y !== 2'd2) $fatal("FAIL pca replace constant");
        assign y = a;
        #1 if (y !== 2'd1) $fatal("FAIL pca replace reactivate");
        b = 2'd2;
        #1 if (y !== 2'd1) $fatal("FAIL pca replace old b active");
        deassign y;
        $display("PASS pca replace");
        $finish;
    end
endmodule
