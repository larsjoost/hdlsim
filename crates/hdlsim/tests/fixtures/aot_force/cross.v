`timescale 1ns/1ps
module aot_force_cross;
    reg clk = 0;
    reg [3:0] q = 0;
    always #5 clk = ~clk;
    always @(posedge clk) q = 4'h2;
    initial begin
        force q = 4'hf;
        #12 $display("q=%h", q);
        release q;
        #8 $display("q=%h", q);
        $display("PASS force cross");
        $finish;
    end
endmodule
