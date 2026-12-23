`timescale 1ns/1ps
module aot_force_partial_fallback;
    reg [3:0] q = 0;
    initial begin
        force q[0] = 1'b1;
        #1 $display("q=%h", q);
        release q[0];
        $display("PASS force partial fallback");
        $finish;
    end
endmodule
