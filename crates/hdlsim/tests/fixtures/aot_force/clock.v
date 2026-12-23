`timescale 1ns/1ps
module aot_force_clock;
    reg clk = 0;
    always #5 clk = ~clk;
    initial begin
        force clk = 1'b1;
        #12 $display("clk=%b", clk);
        release clk;
        #6 $display("clk=%b", clk);
        $display("PASS force clock");
        $finish;
    end
endmodule
