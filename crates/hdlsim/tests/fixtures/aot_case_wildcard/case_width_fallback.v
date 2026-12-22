`timescale 1ns/1ps
module aot_case_width_fallback;
    reg [5:0] sel = 6'b000100;
    initial begin
        #1;
        casez (sel)
            4'b01zz: $display("FAIL case width fallback");
            default: $display("PASS case width fallback");
        endcase
        $finish;
    end
endmodule
