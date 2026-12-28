`timescale 1ns/1ps
module aot_force_cont_partial_fallback;
    reg [7:0] a;
    wire [7:0] y;
    assign y[3:0] = a[3:0];
    assign y[7:4] = 4'h5;
    initial begin
        a = 8'h11;
        force y = 8'haa;
        #1 $display("y=%h", y);
        release y;
        #1 $display("y2=%h", y);
        $display("PASS force cont partial fallback");
        $finish;
    end
endmodule
