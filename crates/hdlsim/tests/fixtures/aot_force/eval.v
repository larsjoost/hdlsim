`timescale 1ns/1ps
module aot_force_eval;
    reg [3:0] q = 0;
    initial begin
        force q = 4'hf;
        q = (1 / 0);
        $display("FAIL force eval");
        $finish;
    end
endmodule
