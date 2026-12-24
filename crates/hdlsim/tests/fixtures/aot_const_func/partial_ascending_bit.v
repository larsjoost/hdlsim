`timescale 1ns/1ps
module aot_const_func_partial_ascending_bit;
    reg [3:0] value = 4'h0;
    function automatic [3:0] choose(input reg [3:0] value);
        reg [0:3] tmp;
        begin
            tmp = value;
            tmp[0] = 1'b1;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_ascending_bit=%h", choose(value));
        $display("PASS const func partial ascending bit");
        $finish;
    end
endmodule
