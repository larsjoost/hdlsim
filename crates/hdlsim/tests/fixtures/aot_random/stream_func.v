`timescale 1ns/1ps
module aot_stream_func_basic;
    function [7:0] reverse_bits(input [7:0] value);
        begin
            reverse_bits = {<<{value}};
        end
    endfunction
    reg [7:0] r;
    initial begin
        r = reverse_bits(8'b11110000);
        $display("r=%b", r);
        r = reverse_bits(8'b10101010);
        $display("r=%b", r);
        $display("PASS stream func basic");
        $finish;
    end
endmodule
