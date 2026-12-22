`timescale 1ns/1ps
module aot_display_multi;
    reg [7:0] a = 8'h2a;
    reg [7:0] b = 8'h05;
    initial begin
        $display("A", a, b);
        $write("B", a);
        $display("C", b);
        $display(a, b);
        $display("D{a}", a);
        $display("PASS display multi");
        $finish(1);
    end
endmodule
