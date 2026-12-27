`timescale 1ns/1ps
module aot_display_short_strings;
    reg [6:0] short = 7'h21;
    reg [13:0] pair = 14'h2142;
    initial begin
        #1;
        $display("short=%s pair=%s literal=%s", short, pair, 7'h21);
        short = 7'h22;
        pair = 14'h2243;
        #1;
        $display("short=%s pair=%s", short, pair);
        $display("PASS display short strings");
        $finish;
    end
endmodule
