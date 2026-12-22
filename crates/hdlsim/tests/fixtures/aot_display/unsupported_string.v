`timescale 1ns/1ps
module aot_display_string_fallback;
    reg [3:0] s = 4'h1;
    initial begin
        $display("string=%s", s);
        $display("PASS display string fallback");
        $finish;
    end
endmodule
