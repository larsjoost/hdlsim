`timescale 1ns/1ps
module aot_display_wide_fallback;
    initial begin
        $display("wide=%h", 129'h1);
        $display("PASS display wide fallback");
        $finish;
    end
endmodule
