`timescale 1ns/1ps
module aot_urandom_range_basic;
    reg [31:0] r;
    initial begin
        r = $urandom_range(10);
        $display("range_10=%0d", r);
        r = $urandom_range(5, 15);
        $display("range_5_15=%0d", r);
        r = $urandom_range(100);
        $display("range_100=%0d", r);
        $display("PASS urandom_range basic");
        $finish;
    end
endmodule
