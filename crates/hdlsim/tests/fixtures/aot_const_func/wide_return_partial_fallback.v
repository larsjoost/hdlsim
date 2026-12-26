`timescale 1ns/1ps
module aot_const_func_wide_return_partial_fallback;
    reg [63:0] value;
    reg [3:0] result;
    function automatic [64:0] identity(input reg [63:0] value);
        begin
            identity = value;
            identity[64] = 1'b1;
        end
    endfunction
    initial begin
        value = 64'h3;
        #1;
        result = identity(value);
        $display("wide_return_partial=%h", result);
        $display("PASS const func wide return partial fallback");
        $finish;
    end
endmodule
