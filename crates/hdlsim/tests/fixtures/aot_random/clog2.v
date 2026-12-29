`timescale 1ns/1ps
module aot_clog2_basic;
    reg [31:0] r;
    initial begin
        r = $clog2(8);
        $display("clog2_8=%0d", r);
        r = $clog2(1);
        $display("clog2_1=%0d", r);
        r = $clog2(16);
        $display("clog2_16=%0d", r);
        r = $clog2(100);
        $display("clog2_100=%0d", r);
        $display("PASS clog2 basic");
        $finish;
    end
endmodule
