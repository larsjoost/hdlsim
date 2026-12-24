`timescale 1ns/1ps
module aot_const_func_nested_literal_body;
    reg [3:0] a = 4'h1;
    function automatic [3:0] id4(input reg [3:0] value);
        id4 = value;
    endfunction
    function automatic [3:0] add(input reg [3:0] lhs, input reg [3:0] rhs);
        add = lhs + rhs;
    endfunction
    function automatic [3:0] nested(input reg [3:0] value);
        nested = id4(id4(4'h1)) + add(4'h1, 4'h2) + value;
    endfunction
    initial begin
        $display("nested_literal_body=%h", nested(a));
        $display("PASS const func nested literal body");
        $finish;
    end
endmodule
