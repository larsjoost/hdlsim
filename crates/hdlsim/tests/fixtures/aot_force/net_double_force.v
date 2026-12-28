`timescale 1ns/1ps
module aot_force_net_double_force;
    reg [7:0] a;
    wire [7:0] y;
    assign y = a;
    initial begin
        a = 8'h11;
        force y = 8'haa;
        #1 force y = 8'hbb;
        #1 $display("y=%h", y);
        release y;
        #1 $display("y2=%h", y);
        $display("PASS force net double");
        $finish;
    end
endmodule
