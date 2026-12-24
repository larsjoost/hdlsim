`timescale 1ns/1ps
module aot_const_func_partial_dynamic_width_fallback;
    reg [2:0] index = 3'd4;
    function automatic [3:0] choose(input reg [3:0] value, input reg [2:0] index);
        reg [3:0] tmp;
        begin
            tmp = value;
            tmp[index] = 1'b1;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_width=%h", choose(4'h0, index));
        $display("PASS const func partial dynamic width fallback");
        $finish;
    end
endmodule
