`timescale 1ns/1ps
module aot_force_nba;
    reg [3:0] q = 0;
    initial begin
        force q = 4'hf;
        q <= 4'h2;
        #1 $display("q=%h", q);
        release q;
        q <= 4'h3;
        #1 $display("q=%h", q);
        force q = 4'hf;
        q <= 4'h4;
        release q;
        #1 $display("q=%h", q);
        $display("PASS force nba");
        $finish;
    end
endmodule
