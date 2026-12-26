`timescale 1ns/1ps
module aot_case_width_call_fallback;
    reg [5:0] sel = 6'b000100;
    function [5:0] identity(input [5:0] value);
        identity = value;
    endfunction
    initial begin
        #1;
        casez (identity(sel))
            4'b01zz: $display("FAIL narrow call X extension");
            default: $display("PASS case width call fallback");
        endcase
        $finish;
    end
endmodule
