`timescale 1ns/1ps
module aot_const_func_local_fallback;
    function automatic [3:0] local_mix(input reg [3:0] a, input reg [3:0] b);
        reg [3:0] tmp;
        begin
            tmp = a & b;
            local_mix = tmp | a;
        end
    endfunction
    initial begin
        $display("local=%h", local_mix(4'h6, 4'h3));
        $display("PASS const func local fallback");
        $finish;
    end
endmodule
