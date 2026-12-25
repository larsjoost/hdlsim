`timescale 1ns/1ps
module aot_const_func_wide_arg_expr_fallback;
    reg [64:0] a;
    reg [64:0] b;
    function automatic [3:0] low_bits(input reg [64:0] value);
        low_bits = value;
    endfunction
    initial begin
        a = 65'h1_0000_0000_0000_0001;
        b = 65'h1;
        #1;
        $display("wide_arg_expr=%h", low_bits(a ^ b));
        $display("PASS const func wide arg expr fallback");
        $finish;
    end
endmodule
