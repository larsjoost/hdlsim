`timescale 1ns/1ps
module aot_monitor_stateless;
    reg [3:0] a = 4'd0;
    reg enable = 1'b0;
    always @(enable) begin
        $monitor("s=%0d", a);
    end
    initial begin
        #1 enable = 1'b1;
        #1 a = 4'd1;
        #1 enable = 1'b0;
        #1 a = 4'd2;
        #1 $display("PASS monitor stateless");
        $finish;
    end
endmodule
