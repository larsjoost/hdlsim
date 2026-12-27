`timescale 1ns/1ps
module aot_monitor_strength;
    reg bit = 1'b1;
    reg [7:0] a = 8'ha5;
    reg [3:0] n = 4'h0;
    initial begin
        $monitor("bit=%v a=%v n=%v", bit, a, n);
        #1 n = 4'h1;
        #1 $display("PASS monitor strength");
        $finish;
    end
endmodule
