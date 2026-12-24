`timescale 1ns/1ps
module aot_const_func_partial_return_uninit_fallback;
    function automatic [3:0] choose;
        begin
            choose[1:0] = 2'b11;
        end
    endfunction
    initial begin
        $display("partial_return_uninit=%h", choose());
        $display("PASS const func partial return uninit fallback");
        $finish;
    end
endmodule
