`timescale 1ns/1ps
module aot_monitor_call_fallback;
    reg [3:0] a = 4'd0;
    function [3:0] identity(input [3:0] value);
        identity = value;
    endfunction
    initial begin
        $monitor("bad=%0d", identity(a));
        #1 a = 4'd1;
        #1 $display("PASS monitor call fallback");
        $finish;
    end
endmodule
