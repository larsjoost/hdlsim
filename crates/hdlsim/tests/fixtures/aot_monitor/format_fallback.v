`timescale 1ns/1ps
module aot_monitor_format_fallback;
    reg [3:0] a = 4'd0;
    initial begin
        $monitor("bad=%f", a);
        #1 a = 4'd1;
        #1 $display("PASS monitor format fallback");
        $finish;
    end
endmodule
