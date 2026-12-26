`timescale 1ns/1ps
module aot_const_func_wide_arg_expr;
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
        if (low_bits(a ^ b) !== 4'h0) $fatal("FAIL wide arg xor expression");
        $display("wide_arg_shift=%h", low_bits(a >> 64));
        if (low_bits(a >> 64) !== 4'h1) $fatal("FAIL wide arg shift expression");
        $display("wide_arg_and=%h", low_bits(a & b));
        if (low_bits(a & b) !== 4'h1) $fatal("FAIL wide arg and expression");
        $display("PASS const func wide arg expr");
        $finish;
    end
endmodule
