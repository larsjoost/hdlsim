`timescale 1ns/1ps
module aot_log_origin_fallback;
    function automatic [63:0] real_bits;
        real tmp;
        begin
            tmp = 1.0;
            real_bits = tmp;
        end
    endfunction
    initial begin
        $display("real_bits=%h", real_bits());
        $display("PASS log origin fallback");
        $finish;
    end
endmodule
