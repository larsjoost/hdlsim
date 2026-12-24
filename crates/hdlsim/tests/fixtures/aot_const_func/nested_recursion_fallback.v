`timescale 1ns/1ps
module aot_const_func_nested_recursion_fallback;
    function automatic [3:0] countdown(input reg [3:0] value);
        begin
            if (value == 0)
                countdown = 4'h0;
            else
                countdown = countdown(value - 1'b1);
        end
    endfunction
    initial begin
        $display("nested_recursion=%h", countdown(4'd3));
        $display("PASS const func nested recursion fallback");
        $finish;
    end
endmodule
