`timescale 1ns/1ps
module aot_case_wild_stateless;
    reg [3:0] sel = 0;
    reg [2:0] result = 3;
    always @(sel) begin
        casez (sel)
            4'b01zz: result = 2;
            default: result = 3;
        endcase
    end
    initial begin
        #1;
        if (result !== 3) $display("FAIL stateless initial got=%d", result);
        sel = 4'b0100;
        #1;
        if (result !== 2) $display("FAIL stateless match got=%d", result);
        sel = 4'b0010;
        #1;
        if (result !== 3) $display("FAIL stateless default got=%d", result);
        $display("PASS case wild stateless");
        $finish;
    end
endmodule
