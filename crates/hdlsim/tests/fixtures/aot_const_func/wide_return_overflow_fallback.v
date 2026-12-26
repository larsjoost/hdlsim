`timescale 1ns/1ps
module aot_const_func_wide_return_overflow_fallback;
    reg [63:0] value;
    reg [3:0] result;
    function automatic [128:0] identity(input reg [63:0] value);
        identity = value;
    endfunction
    initial begin
        value = 64'h3;
        #1;
        result = identity(value);
        $display("wide_return_overflow=%h", result);
        $display("PASS const func wide return overflow fallback");
        $finish;
    end
endmodule
