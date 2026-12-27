`timescale 1ns/1ps
module aot_display_short_unknown_fallback;
    reg [6:0] short = 7'bxxxxxxx;
    initial begin
        #1;
        $display("bad=%s", short);
        $display("PASS display short unknown fallback");
        $finish;
    end
endmodule
