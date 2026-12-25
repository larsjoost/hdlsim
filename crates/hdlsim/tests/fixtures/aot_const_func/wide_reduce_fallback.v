`timescale 1ns/1ps
module aot_const_func_wide_reduce_fallback;
    reg [64:0] value;
    function automatic [3:0] parity(input reg [64:0] value);
        parity = {3'b000, ^value};
    endfunction
    initial begin
        value = 65'h1_0000_0000_0000_0001;
        #1;
        $display("wide_reduce=%h", parity(value));
        $display("PASS const func wide reduce fallback");
        $finish;
    end
endmodule
