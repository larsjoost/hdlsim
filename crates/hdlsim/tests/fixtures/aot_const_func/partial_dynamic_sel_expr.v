`timescale 1ns/1ps
module aot_const_func_partial_dynamic_sel_expr;
    function automatic [4:0] choose(input reg [4:0] value, input reg [1:0] index);
        reg [4:0] tmp;
        begin
            tmp = value;
            tmp[(index + 1'b1) +: 2] = 4'hf;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_sel_expr=%h %h %h %h", choose(5'h0, 2'd0), choose(5'h0, 2'd1), choose(5'h0, 2'd2), choose(5'h0, 2'd3));
        $display("PASS const func partial dynamic sel expr");
        $finish;
    end
endmodule
