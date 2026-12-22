`timescale 1ns/1ps
module aot_case_wild_fallback;
    reg [3:0] sel = 4'b1000;
    reg [3:0] pattern = 4'b1zzz;
    initial begin
        #1;
        casez (sel)
            pattern: $display("FAIL case wild fallback");
            default: $display("PASS case wild fallback");
        endcase
        $finish;
    end
endmodule
