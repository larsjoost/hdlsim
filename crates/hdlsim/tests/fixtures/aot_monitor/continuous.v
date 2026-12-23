`timescale 1ns/1ps
module aot_monitor_continuous;
    reg [3:0] a = 4'd0;
    wire [3:0] x;
    assign x = a + 4'd1;
    initial begin
        $monitor("x=%0d", x);
        #1 a = 4'd1;
        #1 a = 4'd2;
        #1 $display("PASS monitor continuous");
        $finish;
    end
endmodule
