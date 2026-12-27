`timescale 1ns/1ps
module aot_display_real_call_fallback;
    real r = 1.5;
    function real real_identity(input real value);
        real_identity = value;
    endfunction
    initial begin
        #1;
        $display("bad=%f", real_identity(r));
        $display("PASS display real call fallback");
        $finish;
    end
endmodule
