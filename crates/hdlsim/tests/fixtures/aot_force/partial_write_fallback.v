`timescale 1ns/1ps
module aot_force_partial_write_fallback;
    reg [3:0] q = 0;
    initial begin
        force q = 4'hf;
        q[0] = 1'b0;
        #1 $display("q=%h", q);
        release q;
        $display("PASS force partial write fallback");
        $finish;
    end
endmodule
