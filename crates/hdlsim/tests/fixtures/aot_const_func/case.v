`timescale 1ns/1ps
module aot_const_func_case;
    function automatic [3:0] choose(input reg [3:0] a);
        case (a)
            4'h0: choose = 4'h1;
            4'h1, 4'h2: choose = 4'h2;
            default: choose = 4'h3;
        endcase
    endfunction
    function automatic [3:0] no_default(input reg [3:0] a);
        reg [3:0] tmp;
        begin
            tmp = 4'h0;
            case (a)
                4'h0: tmp = 4'h1;
            endcase
            no_default = tmp;
        end
    endfunction
    initial begin
        $display("choose=%h%h%h no_default=%h%h", choose(4'h0), choose(4'h1), choose(4'h4), no_default(4'h0), no_default(4'h1));
        $display("PASS const func case");
        $finish;
    end
endmodule
