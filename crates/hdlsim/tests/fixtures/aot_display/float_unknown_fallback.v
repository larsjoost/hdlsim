`timescale 1ns/1ps
module aot_display_float_unknown_fallback;
    reg [7:0] a = 8'hxx;
    initial begin
        #1;
        $display("bad=%f", a);
        $display("PASS display float unknown fallback");
        $finish;
    end
endmodule
