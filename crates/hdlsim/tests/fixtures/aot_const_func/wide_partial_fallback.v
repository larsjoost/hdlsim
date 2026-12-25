`timescale 1ns/1ps
module aot_const_func_wide_partial_fallback;
    reg [64:0] value;
    function automatic [3:0] parity(input reg [64:0] value);
        begin
            value[64] = 1'b0;
            parity = {3'b000, ^value};
        end
    endfunction
    initial begin
        value = 65'h1_0000_0000_0000_0001;
        #1;
        $display("wide_partial=%h", parity(value));
        $display("PASS const func wide partial fallback");
        $finish;
    end
endmodule
