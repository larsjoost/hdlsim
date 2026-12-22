`timescale 1ns/1ps
module aot_case_wild;
    reg [3:0] sel;
    reg [3:0] expected;
    integer i;
    initial begin
        for (i = 0; i < 3; i = i + 1) begin
            case (i)
                0: begin sel = 4'b1000; expected = 1; end
                1: begin sel = 4'b0100; expected = 2; end
                default: begin sel = 4'b0010; expected = 3; end
            endcase
            #1;
            casez (sel)
                4'b1zzz: begin end
                4'b01zz: begin end
                default: begin end
            endcase
            casez (sel)
                4'b1zzz: if (expected !== 1) $display("FAIL casez first got=%d expected=%d", expected, 1);
                4'b01zz: if (expected !== 2) $display("FAIL casez second got=%d expected=%d", expected, 2);
                default: if (expected !== 3) $display("FAIL casez default got=%d expected=%d", expected, 3);
            endcase
            casex (sel)
                4'bx1zz: if (expected !== 2) $display("FAIL casex wildcard got=%d", expected);
                default: if (expected !== 1 && expected !== 3) $display("FAIL casex default got=%d", expected);
            endcase
        end
        $display("PASS case wild");
        $finish;
    end
endmodule
