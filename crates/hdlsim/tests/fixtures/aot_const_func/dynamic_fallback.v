`timescale 1ns/1ps
module aot_const_func_dynamic_fallback;
    reg a = 1'b1;
    function automatic identity(input reg value);
        identity = value;
    endfunction
    initial begin
        $display("dynamic=%b", identity(a));
        $display("PASS const func dynamic fallback");
        $finish;
    end
endmodule
