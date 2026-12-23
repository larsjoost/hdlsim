`timescale 1ns/1ps
module aot_monitor_multi;
    reg [3:0] a = 4'd0;
    reg [3:0] b = 4'd0;
    initial begin
        $monitor("a=%h b=%b", a, b);
        #1 a = 4'd1;
        #1 b = 4'd1;
        #1 a = 4'd1;
        #1 $display("PASS monitor multi");
        $finish;
    end
endmodule
