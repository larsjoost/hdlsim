`timescale 1ns/1ps
module aot_pca_direct_random_loop;
    reg [31:0] y = 0;
    initial begin
        #1 assign y = $random;
        #1 $display("unreachable=%h", y);
        #1 deassign y;
        $finish;
    end
endmodule
