`timescale 1ns/1ps
module aot_const_func_wide_reduce_unknown_literal_fallback;
    reg [64:0] unused;
    reg result;
    function automatic parity(input reg [64:0] unused);
        parity = ^65'bx;
    endfunction
    initial begin
        unused = 65'h0;
        #1;
        result = parity(unused);
        $display("wide_reduce_unknown_literal=%b", result);
        $display("PASS const func wide reduce unknown literal fallback");
        $finish;
    end
endmodule
