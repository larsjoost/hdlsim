`timescale 1ns/1ps
module aot_divzero_cont;
    reg [7:0] a;
    reg [7:0] b;
    wire [7:0] y;
    assign y = a / b;
    initial begin
        a = 8'h12;
        b = 8'h00;
        #5;
        $display("FAIL cont continued y=%h", y);
    end
endmodule
