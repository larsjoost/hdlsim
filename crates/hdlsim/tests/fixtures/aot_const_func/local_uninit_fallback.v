`timescale 1ns/1ps
module aot_const_func_local_uninit_fallback;
    function automatic [3:0] uninitialized;
        reg [3:0] tmp;
        begin
            uninitialized = tmp;
        end
    endfunction
    initial begin
        $display("local_uninit=%h", uninitialized());
        $display("PASS const func local uninit fallback");
        $finish;
    end
endmodule
