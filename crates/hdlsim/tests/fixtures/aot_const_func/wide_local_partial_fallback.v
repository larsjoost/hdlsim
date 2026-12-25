`timescale 1ns/1ps
module aot_const_func_wide_local_partial_fallback;
    reg [63:0] value;
    function automatic [3:0] identity(input reg [63:0] value);
        reg [64:0] tmp;
        begin
            tmp = value;
            tmp[64] = 1'b1;
            identity = tmp >> 64;
        end
    endfunction
    initial begin
        value = 64'h3;
        #1;
        $display("wide_local_partial=%h", identity(value));
        $display("PASS const func wide local partial fallback");
        $finish;
    end
endmodule
