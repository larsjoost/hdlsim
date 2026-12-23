`timescale 1ns/1ps
module aot_const_func_width_fallback;
    function automatic [3:0] id4(input reg [3:0] value);
        id4 = value;
    endfunction
    initial begin
        $display("width=%h", id4(1'b1));
        $display("PASS const func width fallback");
        $finish;
    end
endmodule
