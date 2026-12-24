`timescale 1ns/1ps
module aot_const_func_partial_dynamic_expr_local;
    function automatic [3:0] choose;
        reg [3:0] tmp;
        reg [1:0] index;
        begin
            tmp = 4'h0;
            index = 3'hf;
            tmp[index + 1'b1] = 1'b1;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_expr_local=%h", choose());
        $display("PASS const func partial dynamic expr local");
        $finish;
    end
endmodule
