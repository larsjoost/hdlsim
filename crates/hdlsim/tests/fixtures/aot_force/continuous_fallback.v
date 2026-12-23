`timescale 1ns/1ps
module aot_force_continuous_fallback;
    reg [3:0] d = 4'ha;
    wire [3:0] q = d;
    initial begin
        force q = 4'hf;
        #1 $display("q=%h", q);
        release q;
        d = 4'h5;
        #1 $display("q=%h", q);
        $display("PASS force continuous fallback");
        $finish;
    end
endmodule
