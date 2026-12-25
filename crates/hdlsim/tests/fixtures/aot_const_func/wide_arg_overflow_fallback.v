`timescale 1ns/1ps
module aot_const_func_wide_arg_overflow_fallback;
    reg [64:0] high;
    reg [63:0] low;
    function automatic [3:0] parity(input reg [128:0] value);
        parity = {3'b000, ^value};
    endfunction
    initial begin
        high = 65'h1_0000_0000_0000_0000;
        low = 64'h1;
        #1;
        $display("wide_arg_overflow=%h", parity({high, low}));
        $display("PASS const func wide arg overflow fallback");
        $finish;
    end
endmodule
