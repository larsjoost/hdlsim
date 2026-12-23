`timescale 1ns/1ps
module aot_force_force_eval_fallback;
    reg [3:0] q = 0;
    initial begin
        force q = (1 / 0);
        $display("FAIL force RHS eval");
        $finish;
    end
endmodule
