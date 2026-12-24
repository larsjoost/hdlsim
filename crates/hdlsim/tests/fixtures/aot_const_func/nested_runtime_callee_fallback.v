`timescale 1ns/1ps
module aot_const_func_nested_runtime_callee_fallback;
    function automatic [3:0] partial;
        reg [3:0] tmp;
        begin
            tmp = 4'h0;
            tmp[1:0] = 2'b11;
            partial = tmp;
        end
    endfunction
    function automatic [3:0] outer;
        outer = partial();
    endfunction
    initial begin
        $display("nested_runtime_callee=%h", outer());
        $display("PASS const func nested runtime callee fallback");
        $finish;
    end
endmodule
