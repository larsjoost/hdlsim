`timescale 1ns/1ps
module aot_const_func_case_uninit_runtime_fallback;
    reg [3:0] value = 4'h1;
    function automatic [3:0] choose(input reg [3:0] value);
        reg [3:0] tmp;
        begin
            case (value)
                4'h0: tmp = 4'h1;
            endcase
            choose = tmp;
        end
    endfunction
    initial begin
        $display("case_uninit_runtime=%h", choose(value));
        $display("PASS const func case uninit runtime fallback");
        $finish;
    end
endmodule
