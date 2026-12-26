`timescale 1ns/1ps
module aot_const_func_wide_return_index_fallback;
    reg [63:0] value;
    reg [3:0] result;
    function automatic [64:0] identity(input reg [63:0] value);
        identity = value;
    endfunction
    initial begin
        value = 64'h1;
        result = 4'h0;
        #1;
        result[identity(value)] = 1'b1;
        $display("wide_return_index=%h", result);
        $display("PASS const func wide return index fallback");
        $finish;
    end
endmodule
