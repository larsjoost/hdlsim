`timescale 1ns/1ps
module aot_const_func_nested_unsupported_callee_fallback;
    function automatic [3:0] bad(input reg [3:0] value, input reg [2:0] index);
        reg [3:0] tmp;
        begin
            tmp = value;
            tmp[index] = 1'b1;
            bad = tmp;
        end
    endfunction
    function automatic [3:0] outer(input reg [3:0] value);
        outer = bad(value, 3'd4);
    endfunction
    initial begin
        $display("nested_unsupported_callee=%h", outer(4'h0));
        $display("PASS const func nested unsupported callee fallback");
        $finish;
    end
endmodule
