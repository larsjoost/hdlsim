`timescale 1ns/1ps
module aot_const_func_case_choice_value_overflow_fallback;
    function automatic [3:0] choose(input reg [3:0] value);
        case (value)
            8'hFF: choose = 4'h3;
            default: choose = 4'h2;
        endcase
    endfunction
    initial begin
        $display("choice_value_overflow=%h", choose(4'h1));
        $display("PASS const func case choice value overflow fallback");
        $finish;
    end
endmodule
