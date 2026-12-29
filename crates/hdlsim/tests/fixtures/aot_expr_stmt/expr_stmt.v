`timescale 1ns/1ps
module aot_expr_stmt;
    function automatic [3:0] increment(input [3:0] value);
        increment = value + 1;
    endfunction
    function automatic [3:0] countdown(input [3:0] value);
        if (value == 0)
            countdown = 0;
        else
            countdown = countdown(value - 1'b1);
    endfunction
    initial begin
        // Expression statements: function calls whose return value is discarded.
        // The interpreter evaluates them for side effects; AOT must too.
        increment(4'd5);
        countdown(4'd3);
        $display("PASS expr stmt");
        $finish;
    end
endmodule
