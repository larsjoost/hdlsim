`timescale 1ns/1ps
module aot_const_func_partial_width64;
    reg [63:0] value = 64'h0123_4567_89ab_cdef;
    function automatic [63:0] choose(input reg [63:0] value);
        reg [63:0] tmp;
        begin
            tmp = 64'h0;
            tmp[63:0] = value;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_width64=%h", choose(value));
        $display("PASS const func partial width64");
        $finish;
    end
endmodule
