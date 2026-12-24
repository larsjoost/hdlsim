`timescale 1ns/1ps
module aot_const_func_case_choice_width_runtime_fallback;
    reg [3:0] value = 4'h1;
    function automatic [3:0] choose(input reg [3:0] value);
        case (value)
            1'b1: choose = 4'h1;
            default: choose = 4'h2;
        endcase
    endfunction
    initial begin
        $display("case_choice_width_runtime=%h", choose(value));
        $display("PASS const func case choice width runtime fallback");
        $finish;
    end
endmodule
