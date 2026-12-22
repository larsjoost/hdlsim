`timescale 1ns/1ps
module aot_display_unsupported;
    reg [7:0] a = 8'h05;
    initial begin
        $display("real=%f", a);
        $display("PASS display unsupported fallback");
        $finish;
    end
endmodule
