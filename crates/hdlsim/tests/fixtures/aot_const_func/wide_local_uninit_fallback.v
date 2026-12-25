`timescale 1ns/1ps
module aot_const_func_wide_local_uninit_fallback;
    reg [63:0] value;
    function automatic [3:0] identity(input reg [63:0] value);
        reg [64:0] tmp;
        identity = tmp >> 64;
    endfunction
    initial begin
        value = 64'h3;
        #1;
        $display("wide_local_uninit=%h", identity(value));
        $display("PASS const func wide local uninit fallback");
        $finish;
    end
endmodule
