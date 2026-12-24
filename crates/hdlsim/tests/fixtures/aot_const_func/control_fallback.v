`timescale 1ns/1ps
module aot_const_func_control_fallback;
    function automatic [3:0] choose(input reg [3:0] a);
        if (a == 0)
            choose = 4'h1;
        else
            choose = 4'h2;
    endfunction
    initial begin
        $display("choose=%h", choose(4'h0));
        $display("PASS const func control fallback");
        $finish;
    end
endmodule
