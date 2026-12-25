`timescale 1ns/1ps
module aot_const_func_wide_unknown_fallback;
    reg [64:0] value;
    function automatic [3:0] mix(input reg [64:0] value);
        mix = value ^ 65'bx;
    endfunction
    initial begin
        value = 65'h0;
        #1;
        $display("wide_unknown=%h", mix(value));
        $display("PASS const func wide unknown fallback");
        $finish;
    end
endmodule
