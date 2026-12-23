`timescale 1ns/1ps
module aot_memfile_unknown_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $writememh("unknown.txt", mem);
        $display("PASS memfile unknown fallback");
        $finish;
    end
endmodule
