`timescale 1ns/1ps
module aot_const_func_wide_return_compare_fallback;
    reg [63:0] value;
    reg [3:0] result;
    function automatic [64:0] compare(input reg [63:0] value);
        compare = value == 64'h0;
    endfunction
    initial begin
        value = 64'h0;
        #1;
        result = compare(value);
        $display("wide_return_compare=%h", result);
        $display("PASS const func wide return compare fallback");
        $finish;
    end
endmodule
