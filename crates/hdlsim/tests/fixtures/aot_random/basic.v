`timescale 1ns/1ps
module aot_random_basic;
    reg [31:0] r1, r2, r3;
    initial begin
        r1 = $random;
        r2 = $random;
        r3 = $urandom;
        $display("r1=%h r2=%h r3=%h", r1, r2, r3);
        $display("PASS random basic");
        $finish;
    end
endmodule
