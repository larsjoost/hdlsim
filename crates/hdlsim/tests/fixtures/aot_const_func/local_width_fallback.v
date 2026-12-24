`timescale 1ns/1ps
module aot_const_func_local_width_fallback;
    function automatic [3:0] widen(input reg value);
        reg [3:0] tmp;
        begin
            tmp = value;
            widen = tmp;
        end
    endfunction
    initial begin
        $display("local_width=%h", widen(1'b1));
        $display("PASS const func local width fallback");
        $finish;
    end
endmodule
