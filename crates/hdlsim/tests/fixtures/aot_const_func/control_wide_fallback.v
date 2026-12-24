`timescale 1ns/1ps
module aot_const_func_control_wide_fallback;
    function automatic [3:0] wide_cond(input reg [64:0] value);
        if (value)
            wide_cond = 4'h1;
        else
            wide_cond = 4'h2;
    endfunction
    initial begin
        $display("wide_cond=%h", wide_cond(65'h1));
        $display("PASS const func control wide fallback");
        $finish;
    end
endmodule
