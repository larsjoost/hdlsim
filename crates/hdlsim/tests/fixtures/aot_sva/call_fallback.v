`timescale 1ns/1ps
module aot_sva_call_fallback;
    reg a = 0;
    function automatic identity(input reg value);
        identity = value;
    endfunction
    initial begin
        a = 1;
        assert (identity(a));
        $display("PASS sva call fallback");
        $finish;
    end
endmodule
