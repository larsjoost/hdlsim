`timescale 1ns/1ps
module aot_const_func_wide_shift_fallback;
    reg [64:0] value;
    reg [64:0] amount;
    function automatic [3:0] shifted(input reg [64:0] value, input reg [64:0] amount);
        shifted = value >> amount;
    endfunction
    initial begin
        value = 65'h1_0000_0000_0000_0001;
        amount = 65'h1;
        #1;
        $display("wide_shift=%h", shifted(value, amount));
        $display("PASS const func wide shift fallback");
        $finish;
    end
endmodule
