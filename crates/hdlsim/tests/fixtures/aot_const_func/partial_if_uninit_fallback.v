`timescale 1ns/1ps
module aot_const_func_partial_if_uninit_fallback;
    function automatic [3:0] choose(input reg value);
        reg [3:0] tmp;
        begin
            if (value)
                tmp = 4'h1;
            tmp[1:0] = 2'b11;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_if_uninit=%h", choose(1'b0));
        $display("PASS const func partial if uninit fallback");
        $finish;
    end
endmodule
