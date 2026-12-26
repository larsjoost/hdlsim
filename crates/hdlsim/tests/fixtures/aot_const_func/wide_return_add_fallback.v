`timescale 1ns/1ps
module aot_const_func_wide_return_add_fallback;
    reg [63:0] value;
    reg [3:0] result;
    function automatic [64:0] identity(input reg [63:0] value);
        identity = value + 65'h1_0000_0000_0000_0000;
    endfunction
    initial begin
        value = 64'h3;
        #1;
        result = identity(value);
        $display("wide_return_add=%h", result);
        $display("PASS const func wide return add fallback");
        $finish;
    end
endmodule
