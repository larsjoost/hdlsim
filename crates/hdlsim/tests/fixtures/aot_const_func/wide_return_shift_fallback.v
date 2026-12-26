`timescale 1ns/1ps
module aot_const_func_wide_return_shift_fallback;
    reg [63:0] value;
    reg [3:0] result;
    function automatic [64:0] identity(input reg [63:0] value);
        identity = 65'h1_0000_0000_0000_0000 | value;
    endfunction
    initial begin
        value = 64'h3;
        #1;
        result = 64'h1 << identity(value);
        $display("wide_return_shift=%h", result);
        $display("PASS const func wide return shift fallback");
        $finish;
    end
endmodule
