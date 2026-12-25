`timescale 1ns/1ps
module aot_const_func_wide_local_reduce_fallback;
    reg [64:0] value;
    function automatic [3:0] parity(input reg [64:0] value);
        reg [64:0] tmp;
        begin
            tmp = value;
            parity = {3'b000, ^tmp};
        end
    endfunction
    initial begin
        value = 65'h1_0000_0000_0000_0001;
        #1;
        $display("wide_local_reduce=%h", parity(value));
        $display("PASS const func wide local reduce fallback");
        $finish;
    end
endmodule
