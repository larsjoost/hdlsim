`timescale 1ns/1ps
module aot_force_width_fallback;
    reg [3:0] q = 0;
    initial begin
        force q = 1'b1;
        #1 $display("q=%h", q);
        release q;
        $display("PASS force width fallback");
        $finish;
    end
endmodule
