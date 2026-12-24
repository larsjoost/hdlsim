`timescale 1ns/1ps
module aot_const_func_partial_bounds_runtime_fallback;
    reg [3:0] value = 4'h0;
    function automatic [3:0] choose(input reg [3:0] value);
        reg [3:0] tmp;
        begin
            tmp = value;
            tmp[4] = 1'b1;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_bounds=%h", choose(value));
        $display("PASS const func partial bounds runtime fallback");
        $finish;
    end
endmodule
