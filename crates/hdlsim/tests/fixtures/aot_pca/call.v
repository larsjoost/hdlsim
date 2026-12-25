`timescale 1ns/1ps
module aot_pca_call;
    reg [1:0] y = 2'd0;
    reg [1:0] d = 2'd1;
    function [1:0] identity(input [1:0] value);
        identity = value;
    endfunction
    initial begin
        #1 assign y = identity(d);
        #1 if (y !== 2'd1) $fatal("FAIL pca call initial");
        d = 2'd2;
        #1 if (y !== 2'd2) $fatal("FAIL pca call follow");
        deassign y;
        d = 2'd3;
        #1 if (y !== 2'd2) $fatal("FAIL pca call hold");
        $display("PASS pca call");
        $finish;
    end
endmodule
