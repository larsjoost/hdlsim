`timescale 1ns/1ps
module aot_monitor_edge;
    reg [3:0] a = 4'd0;
    wire [3:0] x;
    assign x = a + 4'd1;
    always @(posedge x[0]) begin
        $display("edge x=%0d", x);
    end
    initial begin
        $monitor("mon x=%0d", x);
        #1 a = 4'd2;
        #1 $display("PASS monitor edge");
        $finish;
    end
endmodule
