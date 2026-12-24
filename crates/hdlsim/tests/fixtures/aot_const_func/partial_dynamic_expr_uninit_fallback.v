`timescale 1ns/1ps
module aot_const_func_partial_dynamic_expr_uninit_fallback;
    function automatic [3:0] choose(input reg [3:0] value);
        reg [3:0] tmp;
        reg [1:0] index;
        begin
            tmp = value;
            tmp[index + 1'b1] = 1'b1;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_expr_uninit=%h", choose(4'h0));
        $display("PASS const func partial dynamic expr uninit fallback");
        $finish;
    end
endmodule
