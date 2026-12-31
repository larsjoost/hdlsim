`timescale 1ns/1ps
module aot_funcall_x_nested_ops;
    reg [3:0] a = 4'b01x0;
    reg [3:0] b = 4'b0x10;
    reg [3:0] lower = 4'b01x1;
    reg [3:0] upper = 4'bx001;
    reg [3:0] zero = 4'b0000;
    reg [3:0] one = 4'b0001;
    reg [3:0] xbit = 4'b000x;
    reg [1:0] pass_block = 2'b00;
    reg [1:0] pass_pca = 2'b00;
    reg [3:0] and_block = 4'b0000;
    reg [3:0] or_block = 4'b0000;
    reg [3:0] xor_block = 4'b0000;

    function [1:0] identity(input [1:0] value);
        identity = value;
    endfunction
    function [1:0] wrapper(input [3:0] value);
        wrapper = identity(value);
    endfunction
    function [3:0] const_func(input [3:0] value);
        const_func = 4'h5;
    endfunction
    function [3:0] const_wrapper(input [3:0] value);
        const_wrapper = const_func(value);
    endfunction
    function [3:0] and_func(input [3:0] x, input [3:0] y);
        and_func = x & y;
    endfunction
    function [3:0] and_wrapper(input [3:0] x, input [3:0] y);
        and_wrapper = and_func(x, y);
    endfunction
    function [3:0] or_func(input [3:0] x, input [3:0] y);
        or_func = x | y;
    endfunction
    function [3:0] or_wrapper(input [3:0] x, input [3:0] y);
        or_wrapper = or_func(x, y);
    endfunction
    function [3:0] xor_func(input [3:0] x, input [3:0] y);
        xor_func = x ^ y;
    endfunction
    function [3:0] xor_wrapper(input [3:0] x, input [3:0] y);
        xor_wrapper = xor_func(x, y);
    endfunction

    initial begin
        #1;
        $display("direct-lower=%b", wrapper(lower));
        $display("direct-upper=%b", wrapper(upper));
        $display("const=%b", const_wrapper(a));
        $display("and-masked=%b", and_wrapper(zero, xbit));
        $display("or-masked=%b", or_wrapper(one, xbit));
        $display("and=%b", and_wrapper(a, b));
        $display("or=%b", or_wrapper(a, b));
        $display("xor=%b", xor_wrapper(a, b));
        pass_block = wrapper(lower);
        and_block = and_wrapper(a, b);
        or_block = or_wrapper(a, b);
        xor_block = xor_wrapper(a, b);
        #1;
        $display("pass-block=%b", pass_block);
        $display("and-block=%b", and_block);
        $display("or-block=%b", or_block);
        $display("xor-block=%b", xor_block);
        assign pass_pca = wrapper(lower);
        #1 $display("pass-pca=%b", pass_pca);
        $display("PASS funcall x nested ops");
        $finish;
    end
endmodule
