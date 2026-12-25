`timescale 1ns/1ps
module aot_const_func_wide_arg;
    reg [64:0] a;
    reg [64:0] b;
    function automatic [3:0] high_xor(input reg [64:0] a, input reg [64:0] b);
        high_xor = (a ^ b) >> 64;
    endfunction
    function automatic [3:0] summarize(input reg [64:0] a, input reg [64:0] b);
        summarize = high_xor(a, b);
    endfunction
    function automatic [3:0] low_bits(input reg [64:0] value);
        low_bits = value;
    endfunction
    initial begin
        a = 65'h1_0000_0000_0000_0001;
        b = 65'h1;
        #1;
        $display("wide_arg=%h", summarize(a, b));
        $display("wide_arg_low=%h", low_bits(a));
        if (summarize(a, b) !== 4'h1) $fatal("FAIL wide arg high bit");
        if (low_bits(a) !== 4'h1) $fatal("FAIL wide arg truncation");
        a = 65'h3;
        #1;
        if (summarize(a, b) !== 4'h0) $fatal("FAIL wide arg low bits");
        if (low_bits(a) !== 4'h3) $fatal("FAIL wide arg low truncation");
        $display("PASS const func wide arg");
        $finish;
    end
endmodule
