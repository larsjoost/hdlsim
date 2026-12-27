`timescale 1ns/1ps
module aot_display_scope_child;
    initial begin
        #1 $display("child=%m value=%0d", 9);
    end
endmodule
module aot_display_scope;
    aot_display_scope_child uut();
    initial begin
        $display("top=%m value=%0d", 7);
        #2 $display("PASS display scope");
        $finish;
    end
endmodule
