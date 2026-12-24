`timescale 1ns/1ps
module aot_pca_call_chain;
    reg [3:0] y = 4'd0;
    reg [3:0] d = 4'd3;
    function [3:0] leaf(input [3:0] value);
        leaf = value ^ 4'h1;
    endfunction
    function [3:0] middle(input [3:0] value);
        middle = leaf(value) + 1'b1;
    endfunction
    function [3:0] outer(input [3:0] value);
        outer = middle(value) ^ later(value);
    endfunction
    function [3:0] later(input [3:0] value);
        later = value + 2'd2;
    endfunction
    initial begin
        #1 assign y = outer(d);
        #1 if (y !== 4'd6) $fatal("FAIL pca call chain initial");
        d = 4'd4;
        #1 if (y !== 4'd0) $fatal("FAIL pca call chain follow");
        $display("PASS pca call chain");
        $finish;
    end
endmodule
