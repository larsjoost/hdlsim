`timescale 1ns/1ps
module aot_const_func_case_unknown_fallback;
    function automatic [3:0] unknown_sel;
        reg [3:0] tmp;
        begin
            case (tmp)
                4'h0: unknown_sel = 4'h1;
                default: unknown_sel = 4'h2;
            endcase
        end
    endfunction
    initial begin
        $display("unknown_sel=%h", unknown_sel());
        $display("PASS const func case unknown fallback");
        $finish;
    end
endmodule
