`timescale 1ns/1ps
module aot_const_func_case_wide_fallback;
    function automatic [3:0] wide_sel(input reg [64:0] value);
        case (value)
            65'h1: wide_sel = 4'h1;
            default: wide_sel = 4'h2;
        endcase
    endfunction
    initial begin
        $display("wide_sel=%h", wide_sel(65'h1));
        $display("PASS const func case wide fallback");
        $finish;
    end
endmodule
