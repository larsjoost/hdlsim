`timescale 1ns/1ps
module aot_const_func_wide_arg_128;
    reg [127:0] a;
    reg [127:0] b;
    function automatic [3:0] summarize(input reg [127:0] a, input reg [127:0] b);
        summarize = high_xor(a, b);
    endfunction
    function automatic [3:0] high_xor(input reg [127:0] a, input reg [127:0] b);
        high_xor = (a ^ b) >> 127;
    endfunction
    initial begin
        a = {64'h8000_0000_0000_0000, 64'h1};
        b = 128'h1;
        #1;
        $display("wide_arg_128=%h", summarize(a, b));
        if (summarize(a, b) !== 4'h1) $fatal("FAIL wide arg 128 high bit");
        a = 128'h3;
        #1;
        if (summarize(a, b) !== 4'h0) $fatal("FAIL wide arg 128 low bits");
        $display("PASS const func wide arg 128");
        $finish;
    end
endmodule
