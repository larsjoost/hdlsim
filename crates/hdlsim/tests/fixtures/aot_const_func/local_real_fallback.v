`timescale 1ns/1ps
module aot_const_func_local_real_fallback;
    function automatic [63:0] real_bits;
        real tmp;
        begin
            tmp = 1.0;
            real_bits = tmp;
        end
    endfunction
    initial begin
        $display("local_real=%h", real_bits());
        $display("PASS const func local real fallback");
        $finish;
    end
endmodule
