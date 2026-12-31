`timescale 1ns/1ps
module aot_pca_call_arg_fallback;
    reg [1:0] y = 2'd0;
    function [1:0] identity(input [1:0] value);
        identity = value;
    endfunction
    initial begin
        #1 assign y = identity($random);
        #1 $display("value=%b", y);
        #1 deassign y;
        $display("PASS pca call argument fallback");
        $finish;
    end
endmodule
