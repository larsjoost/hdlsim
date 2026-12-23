`timescale 1ns/1ps
module aot_monitor_basic;
    reg [3:0] a = 4'd0;
    initial begin
        $monitor("m=%0d", a);
        #1 a = 4'd1;
        #1 a = 4'd2;
        #1 a = 4'd2;
        #1 $display("PASS monitor basic");
        $finish;
    end
endmodule
