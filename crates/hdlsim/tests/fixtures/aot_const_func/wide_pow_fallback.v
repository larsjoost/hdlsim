`timescale 1ns/1ps
module aot_const_func_wide_pow_fallback;
    reg [64:0] value;
    function automatic [3:0] pow_high(input reg [64:0] value);
        pow_high = (value ** 2) >> 64;
    endfunction
    initial begin
        value = 65'h1_0000_0000_0000_0001;
        #1;
        $display("wide_pow=%h", pow_high(value));
        $display("PASS const func wide pow fallback");
        $finish;
    end
endmodule
