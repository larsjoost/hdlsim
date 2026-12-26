`timescale 1ns/1ps
module aot_monitor_strength_fallback;
    reg [3:0] a = 4'h0;
    initial begin
        $monitor("bad=%v", a);
        #1 a = 4'h1;
        #1 $display("PASS monitor strength fallback");
        $finish;
    end
endmodule
