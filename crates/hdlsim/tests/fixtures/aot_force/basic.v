`timescale 1ns/1ps
module aot_force_basic;
    reg [3:0] q = 0;
    reg [3:0] d = 4'ha;
    initial begin
        q = 4'h1;
        force q = d;
        d = 4'h5;
        q = 4'h2;
        #1 $display("q=%h", q);
        release q;
        #1 $display("q=%h", q);
        q = 4'h3;
        #1 $display("q=%h", q);
        $display("PASS force basic");
        $finish;
    end
endmodule
