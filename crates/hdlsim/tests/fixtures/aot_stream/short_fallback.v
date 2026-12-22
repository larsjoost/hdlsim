`timescale 1ns/1ps
module aot_stream_short;
    reg [2:0] data = 3'b101;
    reg [2:0] reversed;
    initial begin
        #1;
        reversed = {<<2{data}};
        if (reversed !== 3'b1x1) $display("FAIL stream short got=%b", reversed);
        else $display("PASS stream short fallback");
        $finish;
    end
endmodule
