`timescale 1ns/1ps
module aot_const_func_partial_dynamic_expr_left_sub_wide_fallback;
    reg [1:0] index = 2'd1;
    function automatic [3:0] choose(input reg [3:0] value, input reg [1:0] index);
        reg [3:0] tmp;
        begin
            tmp = value;
            tmp[32'd1 - index] = 1'b1;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_expr_left_sub_wide=%h", choose(4'h0, index));
        $display("PASS const func partial dynamic expr left sub wide fallback");
        $finish;
    end
endmodule
