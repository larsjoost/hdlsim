`timescale 1ns/1ps
module aot_monitor_expr;
    reg [3:0] a = 4'd0;
    reg [3:0] b = 4'd1;
    initial begin
        $monitor("sum=%0d", a + b);
        #1 a = 4'd2;
        #1 b = 4'd3;
        #1 $display("PASS monitor expr");
        $finish;
    end
endmodule
