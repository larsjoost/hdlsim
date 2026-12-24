`timescale 1ns/1ps
module aot_const_func_case_matching_fallback;
    function automatic [3:0] choose(input reg [3:0] value);
        casez (value)
            4'b1???: choose = 4'h1;
            default: choose = 4'h2;
        endcase
    endfunction
    initial begin
        $display("matching=%h", choose(4'b1000));
        $display("PASS const func case matching fallback");
        $finish;
    end
endmodule
