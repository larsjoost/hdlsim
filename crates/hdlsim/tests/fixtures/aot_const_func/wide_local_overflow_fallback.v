`timescale 1ns/1ps
module aot_const_func_wide_local_overflow_fallback;
    reg [63:0] value;
    function automatic [3:0] identity(input reg [63:0] value);
        reg [128:0] tmp;
        begin
            tmp = value;
            identity = tmp;
        end
    endfunction
    initial begin
        value = 64'h3;
        #1;
        $display("wide_local_overflow=%h", identity(value));
        $display("PASS const func wide local overflow fallback");
        $finish;
    end
endmodule
