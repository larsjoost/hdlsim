`timescale 1ns/1ps
module max_time_clock;
    reg clk = 0;
    reg [3:0] count = 0;
    always #5 clk = ~clk;
    always @(posedge clk) count <= count + 1'b1;
    initial begin
        #10 $display("ten=%0d", count);
        #10 $display("twenty=%0d", count);
        #10 $display("thirty=%0d", count);
        $finish;
    end
endmodule
