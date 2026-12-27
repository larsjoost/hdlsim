`timescale 1ns/1ps
module aot_case_width_unknown_call_fallback;
    reg [5:0] sel = 6'bxxx100;
    function [5:0] identity(input [5:0] value);
        identity = value;
    endfunction
    initial begin
        #1;
        casez (identity(sel))
            4'b01zz: $display("PASS case width unknown call fallback match");
            default: $display("PASS case width unknown call fallback default");
        endcase
        $finish;
    end
endmodule
