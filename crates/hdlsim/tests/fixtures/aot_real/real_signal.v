`timescale 1ns/1ps
module aot_real_signal;
    real r = 1.5;
    real expected = 3.0;
    initial begin
        r = r + r;
        #1;
        if (r == expected) $display("PASS real signal");
        else $display("FAIL real signal");
        $finish;
    end
endmodule
