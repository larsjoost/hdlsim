`timescale 1ns/1ps
module aot_monitor_scope_child;
    reg [3:0] a = 0;
    initial begin
        $monitor("monitor=%m value=%0d", a);
        #1 a = 1;
        #1 $display("PASS monitor scope");
    end
endmodule
module aot_monitor_scope;
    aot_monitor_scope_child uut();
    initial begin
        #3 $finish;
    end
endmodule
