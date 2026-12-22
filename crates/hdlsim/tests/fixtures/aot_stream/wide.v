`timescale 1ns/1ps
module aot_stream_wide;
    reg [127:0] data = 128'h0123456789abcdeffedcba9876543210;
    reg [127:0] halves;
    reg [127:0] whole;
    initial begin
        #1;
        halves = {<<64{data}};
        whole = {<<128{data}};
        if (halves !== 128'hfedcba98765432100123456789abcdef) $display("FAIL stream wide halves got=%h", halves);
        else if (whole !== data) $display("FAIL stream wide whole got=%h", whole);
        else $display("PASS stream wide");
        $finish;
    end
endmodule
