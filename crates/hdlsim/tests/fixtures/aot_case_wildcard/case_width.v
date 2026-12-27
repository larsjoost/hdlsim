`timescale 1ns/1ps
module aot_case_width;
    reg [5:0] sel = 6'b000100;
    initial begin
        #1;
        casez (sel)
            4'b01zz: $display("FAIL narrow X extension");
            default: $display("PASS case width default");
        endcase
        casez (sel)
            6'b0001zz: $display("PASS case width same");
            default: $display("FAIL same-width positive");
        endcase
        $display("PASS case width");
        $finish;
    end
endmodule
