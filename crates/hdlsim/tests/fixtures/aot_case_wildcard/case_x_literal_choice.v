`timescale 1ns/1ps
module aot_case_x_literal_choice;
    reg [3:0] sel;
    reg [3:0] y;
    initial begin
        sel = 4'b1010;
        y = 4'h0;
        casez (sel)
            4'b10x0: y = 4'h1;
            default: y = 4'h2;
        endcase
        if (y !== 4'h2) $display("FAIL case x literal choice y=%h", y);
        casex (sel)
            4'b10x0: y = 4'h1;
            default: y = 4'h2;
        endcase
        if (y !== 4'h1) $display("FAIL case x literal choice casex y=%h", y);
        $display("PASS case x literal choice");
        $finish;
    end
endmodule
