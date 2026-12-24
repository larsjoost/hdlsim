`timescale 1ns/1ps
module aot_const_func_partial_return_initialized;
    function automatic [3:0] choose;
        begin
            choose = 4'h4;
            choose[1:0] = 2'b11;
        end
    endfunction
    initial begin
        $display("partial_return_initialized=%h", choose());
        $display("PASS const func partial return initialized");
        $finish;
    end
endmodule
