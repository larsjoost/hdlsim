`timescale 1ns/1ps
module aot_display_formats;
    reg [7:0] a = 8'h05;
    reg [7:0] ch = 8'h41;
    reg [15:0] s = "Hi";
    reg [63:0] stamp;
    reg [4:0] narrow = 5'h05;
    reg [64:0] wide = 65'h10000000000000005;
    initial begin
        #10; stamp = $time;
        $display("hex=%h dec=%d bin=%b oct=%o char=%c str=%s time=%t", a, a, a, a, ch, s, stamp);
        $display("unknown=%q trailing", a);
        $display("widths=%h %h %o %o dec=%d", narrow, wide, narrow, wide, wide);
        $display("missing=%h");
        $display("PASS display formats");
        $finish;
    end
endmodule
