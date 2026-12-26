`timescale 1ns/1ps
module aot_const_func_wide_return_case_fallback;
    reg [63:0] value;
    reg [3:0] result;
    function automatic [64:0] identity(input reg [63:0] value);
        identity = value;
    endfunction
    initial begin
        value = 64'h1;
        #1;
        case (identity(value))
            65'h1: result = 4'h1;
            default: result = 4'h0;
        endcase
        $display("wide_return_case=%h", result);
        $display("PASS const func wide return case fallback");
        $finish;
    end
endmodule
