`timescale 1ns/1ps
module aot_monitor_format;
    reg [7:0] a = 8'hff;
    real r = 0.0;
    initial begin
        $monitor("a=%f r=%f e=%e g=%g", a, r, r, r);
        #1 a = 8'hfe; r = 1.25;
        #1 r = 1.5;
        #1 $display("PASS monitor format");
        $finish;
    end
endmodule
