`timescale 1ns/1ps
module aot_display_float_call_fallback;
    reg [7:0] a = 8'h05;
    function [7:0] identity(input [7:0] value);
        identity = value;
    endfunction
    initial begin
        #1;
        $display("bad=%f", identity(a));
        $display("PASS display float call fallback");
        $finish;
    end
endmodule
