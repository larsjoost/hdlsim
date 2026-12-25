`timescale 1ns/1ps
module aot_const_func_wide_local_compare_fallback;
    reg [63:0] value;
    function automatic [3:0] compare(input reg [63:0] value);
        reg [64:0] tmp;
        begin
            tmp = value;
            compare = tmp == 65'h0;
        end
    endfunction
    initial begin
        value = 64'h0;
        #1;
        $display("wide_local_compare=%h", compare(value));
        $display("PASS const func wide local compare fallback");
        $finish;
    end
endmodule
