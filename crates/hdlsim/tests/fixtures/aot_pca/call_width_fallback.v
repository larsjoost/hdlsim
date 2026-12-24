`timescale 1ns/1ps
module aot_pca_call_width_fallback;
    reg [1:0] y = 2'd0;
    reg [3:0] d = 4'h3;
    function [1:0] identity(input [1:0] value);
        identity = value;
    endfunction
    initial begin
        #1 assign y = identity(d);
        #1 if (y !== 2'd3) $fatal("FAIL pca call width");
        $display("PASS pca call width fallback");
        $finish;
    end
endmodule
