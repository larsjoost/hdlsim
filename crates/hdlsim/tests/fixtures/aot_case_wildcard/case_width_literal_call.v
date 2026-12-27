`timescale 1ns/1ps
module aot_case_width_literal_call;
    function [5:0] identity(input [5:0] value);
        identity = value;
    endfunction
    initial begin
        #1;
        casez (identity(6'b000100))
            4'b01zz: $display("FAIL narrow literal call X extension");
            default: $display("PASS case width literal call default");
        endcase
        casez (identity(6'b000100))
            6'b0001zz: $display("PASS case width literal call match");
            default: $display("FAIL same-width literal call");
        endcase
        $display("PASS case width literal call");
        $finish;
    end
endmodule
