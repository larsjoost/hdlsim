`timescale 1ns/1ps
module aot_monitor_repeat;
    reg [3:0] a = 4'd0;
    integer i;
    initial begin
        for (i = 0; i < 2; i = i + 1) begin
            $monitor("r=%0d", a);
            #1 a = a + 4'd1;
        end
        #1 $display("PASS monitor repeat");
        $finish;
    end
endmodule
