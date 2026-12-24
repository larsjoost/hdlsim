`timescale 1ns/1ps
module aot_pca_call_recursion_fallback;
    reg [3:0] y = 4'd0;
    reg [3:0] d = 4'd3;
    function [3:0] countdown(input [3:0] value);
        begin
            if (value == 0)
                countdown = 4'd0;
            else
                countdown = countdown(value - 1'b1);
        end
    endfunction
    initial begin
        #1 assign y = countdown(d);
        #1 if (y !== 4'd0) $fatal("FAIL pca call recursion");
        $display("PASS pca call recursion fallback");
        $finish;
    end
endmodule
