`timescale 1ns/1ps
module aot_const_func_case_selected_partial_fallback;
    function automatic [3:0] selected(input reg [3:0] value);
        reg [3:0] tmp;
        begin
            tmp = 4'h0;
            case (value)
                4'h0: tmp[1:0] = 2'b11;
                default: tmp = 4'h1;
            endcase
            selected = tmp;
        end
    endfunction
    initial begin
        $display("selected=%h", selected(4'h0));
        $display("PASS const func case selected partial fallback");
        $finish;
    end
endmodule
