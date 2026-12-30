`timescale 1ns/1ps
module aot_funcall_x_simple_ops;
    reg [3:0] a = 4'b01x0;
    reg [3:0] b = 4'b0x10;

    function [3:0] const_func(input [3:0] v);
        const_func = 4'h5;
    endfunction

    function [3:0] not_func(input [3:0] v);
        not_func = ~v;
    endfunction

    function [3:0] and_func(input [3:0] x, input [3:0] y);
        and_func = x & y;
    endfunction

    function [3:0] or_func(input [3:0] x, input [3:0] y);
        or_func = x | y;
    endfunction

    function [3:0] xor_func(input [3:0] x, input [3:0] y);
        xor_func = x ^ y;
    endfunction

    function [3:0] pass_func(input [3:0] v);
        pass_func = v;
    endfunction

    initial begin
        #1;
        $display("const=%b", const_func(a));
        $display("not=%b", not_func(a));
        $display("and=%b", and_func(a, b));
        $display("or=%b", or_func(a, b));
        $display("xor=%b", xor_func(a, b));
        $display("pass=%b", pass_func(a));
        $display("PASS funcall x simple ops");
        $finish;
    end
endmodule
