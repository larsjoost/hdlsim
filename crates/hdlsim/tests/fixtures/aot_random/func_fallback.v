`timescale 1ns/1ps
module aot_random_func_fallback;
    function [31:0] get_random;
        begin
            get_random = $random;
        end
    endfunction
    reg [31:0] r;
    initial begin
        r = get_random();
        $display("r=%h", r);
        $display("PASS random func fallback");
        $finish;
    end
endmodule
