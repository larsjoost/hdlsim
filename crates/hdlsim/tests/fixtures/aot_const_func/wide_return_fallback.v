`timescale 1ns/1ps
module aot_const_func_wide_return_fallback;
    reg [64:0] value;
    reg [3:0] result;
    function automatic [64:0] identity(input reg [64:0] value);
        identity = value;
    endfunction
    initial begin
        value = 65'h1_0000_0000_0000_0001;
        #1;
        result = identity(value);
        $display("wide_return=%h", result);
        $display("PASS const func wide return fallback");
        $finish;
    end
endmodule
