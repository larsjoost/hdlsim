`timescale 1ns/1ps
module aot_const_func_partial_reversed_fallback;
    reg [3:0] value = 4'h0;
    function automatic [3:0] choose(input reg [3:0] value);
        reg [0:3] tmp;
        begin
            tmp = value;
            tmp[0] = 1'b1;
            tmp[1:2] = 2'b11;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_reversed=%h", choose(value));
        $display("PASS const func partial reversed fallback");
        $finish;
    end
endmodule
