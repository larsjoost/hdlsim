`timescale 1ns/1ps
module aot_pca_direct_random_invalid_range;
    reg [31:0] a = 0;
    initial begin
        #1 assign a = $urandom_range(1, 0);
        #1 $display("a=%h", a);
        #1 deassign a;
        $display("PASS pca direct random invalid range");
        $finish;
    end
endmodule
