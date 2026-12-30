`timescale 1ns/1ps
module aot_display_real_call_locals;
    real r = 1.5;
    real r2;
    function real real_scale(input real value);
        real scaled;
        begin
            scaled = value * 2.0;
            real_scale = scaled;
        end
    endfunction
    initial begin
        #1;
        r2 = real_scale(r);
        #1;
        if (r2 != 3.0) $fatal(1, "assigned=%f", r2);
        $display("call=%f", real_scale(r));
        $display("PASS display real call locals");
        $finish;
    end
endmodule
