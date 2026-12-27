`timescale 1ns/1ps
module aot_display_proven_calls;
    reg [7:0] a = 8'h05;
    function [7:0] identity(input [7:0] value);
        identity = value;
    endfunction
    function [7:0] nested(input [7:0] value);
        nested = identity(value) + 1'b1;
    endfunction
    initial begin
        #1;
        $display("calls=%f %f %v", identity(a), nested(a), identity(a));
        $display("PASS display proven calls");
        $finish;
    end
endmodule
