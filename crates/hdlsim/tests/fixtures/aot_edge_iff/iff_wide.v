`timescale 1ns/1ps
module iff_wide;
    reg clk = 0;
    reg [63:0] hi = 0;
    reg [63:0] lo = 0;
    reg [7:0] q_sens = 0;
    reg [7:0] q_wait = 0;
    always #5 clk = ~clk;
    always @(posedge clk iff {hi, lo}) q_sens <= q_sens + 1;
    initial begin
        #12; lo = 1;
        #10; lo = 0;
        #10; hi = 1; lo = 1;
        #10; hi = 0; lo = 0;
    end
    initial begin
        @(posedge clk iff {hi, lo}); q_wait = q_wait + 1;
        @(posedge clk iff {hi, lo}); q_wait = q_wait + 1;
        #1;
        if (q_sens == 2 && q_wait == 2) $display("PASS iff wide");
        else $display("FAIL iff wide q_sens=%0d q_wait=%0d", q_sens, q_wait);
        $finish;
    end
endmodule
