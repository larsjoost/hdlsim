`timescale 1ns/1ps
module aot_case_const_expr_choice;
    reg [3:0] sel;
    reg [3:0] y;
    initial begin
        sel = 4'b1010;
        y = 4'h0;
        casez (sel)
            (4'b1010 & 4'b1111): y = 4'h1;
            default: y = 4'h2;
        endcase
        if (y !== 4'h1) $display("FAIL case const expr choice y=%h", y);
        sel = 4'b0101;
        casez (sel)
            (4'b1010 & 4'b1111): y = 4'h1;
            default: y = 4'h2;
        endcase
        if (y !== 4'h2) $display("FAIL case const expr choice default y=%h", y);
        $display("PASS case const expr choice");
        $finish;
    end
endmodule
