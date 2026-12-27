`timescale 1ns/1ps
module aot_monitor_strength_unknown_fallback;
    reg bit = 1'bx;
    initial begin
        $monitor("bad=%v", bit);
        #1 $display("PASS monitor strength unknown fallback");
        $finish;
    end
endmodule
