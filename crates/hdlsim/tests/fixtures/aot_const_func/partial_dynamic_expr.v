`timescale 1ns/1ps
module aot_const_func_partial_dynamic_expr;
    function automatic [3:0] choose(input reg [3:0] value, input reg [1:0] index);
        reg [3:0] tmp;
        begin
            tmp = value;
            tmp[index + 1'b1] = 1'b1;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_expr=%h %h %h %h", choose(4'h0, 2'd0), choose(4'h0, 2'd1), choose(4'h0, 2'd2), choose(4'h0, 2'd3));
        $display("PASS const func partial dynamic expr");
        $finish;
    end
endmodule
