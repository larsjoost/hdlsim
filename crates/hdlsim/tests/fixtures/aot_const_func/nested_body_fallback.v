`timescale 1ns/1ps
module aot_const_func_nested_body_fallback;
    function automatic [3:0] id4(input reg [3:0] value);
        id4 = value;
    endfunction
    function automatic [3:0] add_id(input reg [3:0] a, input reg [3:0] b);
        add_id = id4(a) + id4(b);
    endfunction
    initial begin
        $display("nested_body=%h", add_id(4'h1, 4'h2));
        $display("PASS const func nested body fallback");
        $finish;
    end
endmodule
