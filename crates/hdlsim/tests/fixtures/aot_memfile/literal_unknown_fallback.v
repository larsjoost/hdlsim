`timescale 1ns/1ps
module aot_memfile_literal_unknown_fallback;
    reg [7:0] mem [0:1];
    initial begin
        mem[0] = 8'h12;
        mem[1] = 8'hx2;
        $writememh("literal_unknown.txt", mem);
        $display("PASS memfile literal unknown fallback");
        $finish;
    end
endmodule
