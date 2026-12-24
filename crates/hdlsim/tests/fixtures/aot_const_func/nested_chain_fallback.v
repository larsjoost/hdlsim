`timescale 1ns/1ps
module aot_const_func_nested_chain_fallback;
    function automatic [3:0] id4(input reg [3:0] value);
        id4 = value;
    endfunction
    function automatic [3:0] middle(input reg [3:0] value);
        middle = id4(value);
    endfunction
    function automatic [3:0] outer(input reg [3:0] value);
        outer = middle(value);
    endfunction
    initial begin
        $display("nested_chain=%h", outer(4'h3));
        $display("PASS const func nested chain fallback");
        $finish;
    end
endmodule
