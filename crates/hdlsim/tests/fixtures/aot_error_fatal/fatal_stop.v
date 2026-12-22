`timescale 1ns/1ps
module aot_fatal_single;
    initial begin
        $fatal("expected fatal");
        $display("FAIL fatal continued");
        $finish;
    end
endmodule
