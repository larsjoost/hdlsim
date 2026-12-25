`timescale 1ns/1ps
module aot_const_func_wide_compare_fallback;
    reg [64:0] value;
    function automatic compare(input reg [64:0] value);
        compare = value == 65'h1_0000_0000_0000_0001;
    endfunction
    initial begin
        value = 65'h1_0000_0000_0000_0001;
        #1;
        $display("wide_compare=%b", compare(value));
        $display("PASS const func wide compare fallback");
        $finish;
    end
endmodule
