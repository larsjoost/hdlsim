`timescale 1ns/1ps
module aot_const_func_wide_reduce_runtime_fallback;
    reg [64:0] value;
    reg result;
    function automatic parity(input reg [64:0] value);
        parity = ^value;
    endfunction
    initial begin
        value = 65'h1_0000_0000_0000_0001;
        #1;
        result = parity(value);
        $display("wide_reduce_runtime=%b", result);
        $display("PASS const func wide reduce runtime fallback");
        $finish;
    end
endmodule
