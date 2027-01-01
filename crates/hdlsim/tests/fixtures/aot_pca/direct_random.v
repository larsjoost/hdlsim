`timescale 1ns/1ps
module aot_pca_direct_random;
    reg [1:0] a = 0;
    reg [3:0] b = 0;
    reg [1:0] c = 0;
    initial begin
        #1 assign a = $random;
        #1 $display("random=%b", a);
        #1 assign a = $urandom_range(3);
        #1 $display("reassigned=%b", a);
        #1 deassign a;
        #1 assign b = $urandom_range(15);
        #1 assign c = $urandom;
        #1 $display("random=%b range=%0d urandom=%b", a, b, c);
        #1 deassign b;
        #1 deassign c;
        $display("PASS pca direct random");
        $finish;
    end
endmodule
